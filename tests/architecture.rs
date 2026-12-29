use std::fs;
use std::path::{Path, PathBuf};

fn source_files(dir: &Path) -> Vec<PathBuf> {
    let mut files = Vec::new();
    let mut pending = vec![dir.to_path_buf()];
    while let Some(dir) = pending.pop() {
        for entry in fs::read_dir(&dir).unwrap() {
            let path = entry.unwrap().path();
            if path.is_dir() {
                pending.push(path);
            } else if path.extension().and_then(|ext| ext.to_str()) == Some("rs") {
                files.push(path);
            }
        }
    }
    files
}

fn production_source(path: &Path) -> String {
    let source = fs::read_to_string(path).unwrap();
    let cutoff = source.rfind("#[cfg(test)]").unwrap_or(source.len());
    source[..cutoff].to_string()
}

fn assert_layer_avoids(layer: &str, forbidden: &[&str]) {
    let root = Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("src")
        .join(layer);
    for path in source_files(&root) {
        let source = production_source(&path);
        for needle in forbidden {
            assert!(
                !source.contains(needle),
                "{} must not depend on `{needle}` (found in {})",
                layer,
                path.display()
            );
        }
    }
}

#[test]
fn domain_is_pure() {
    assert_layer_avoids(
        "domain",
        &[
            "std::fs",
            "std::path",
            "std::io",
            "sqlx",
            "reqwest",
            "csv",
            "serde",
            "clap",
            "tokio",
            "async_trait",
            "crate::infrastructure",
            "crate::cli",
            "crate::application",
            "TimeZone::system",
            "Timestamp::now",
            "SystemTime",
            "Instant::now",
            "std::env",
            "std::process",
            "dirs::",
        ],
    );
}

#[test]
fn application_depends_only_on_domain_and_ports() {
    assert_layer_avoids(
        "application",
        &[
            "std::fs",
            "std::path",
            "sqlx",
            "reqwest",
            "csv",
            "clap",
            "tokio",
            "crate::infrastructure",
            "crate::cli",
            "println!",
            "eprintln!",
            "SystemTime",
            "Instant::now",
            "std::env",
            "std::process",
            "dirs::",
        ],
    );
}

#[test]
fn infrastructure_does_not_depend_on_cli() {
    assert_layer_avoids("infrastructure", &["crate::cli", "println!", "eprintln!"]);
}

#[test]
fn cli_does_not_construct_infrastructure_adapters() {
    assert_layer_avoids("cli", &["crate::infrastructure", "sqlx", "reqwest", "csv"]);
}

#[test]
fn legacy_modules_are_gone() {
    let root = Path::new(env!("CARGO_MANIFEST_DIR"));
    for legacy in [
        "src/app",
        "src/models",
        "src/data",
        "src/stats.rs",
        "src/utils.rs",
        "src/config.rs",
        "src/config",
    ] {
        assert!(
            !root.join(legacy).exists(),
            "legacy module `{legacy}` still exists"
        );
    }
}

#[test]
fn destination_adapters_do_not_run_sql_or_print() {
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("src/infrastructure/destinations");
    for path in source_files(&root) {
        let source = production_source(&path);
        for needle in [
            "sqlx",
            "println!",
            "eprintln!",
            "crate::cli",
            "crate::infrastructure::storage",
            "ExportLedger",
        ] {
            assert!(
                !source.contains(needle),
                "destination adapter must not depend on `{needle}` (found in {})",
                path.display()
            );
        }
    }
}

#[test]
fn infrastructure_adapters_do_not_depend_on_each_other() {
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("src/infrastructure");
    let groups = [
        ("lastfm", "crate::infrastructure::storage"),
        ("lastfm", "crate::infrastructure::destinations"),
        ("storage", "crate::infrastructure::lastfm"),
        ("storage", "crate::infrastructure::destinations"),
    ];
    for (dir, forbidden) in groups {
        for path in source_files(&root.join(dir)) {
            let source = production_source(&path);
            assert!(
                !source.contains(forbidden),
                "infrastructure::{dir} must not depend on `{forbidden}` (found in {})",
                path.display()
            );
        }
    }
}
