use serde::Serialize;
use sha2::{Digest, Sha256};
use std::{
    fs,
    io::{Read, Write},
    path::{Path, PathBuf},
    time::Duration,
};
use zip::ZipArchive;

#[derive(Clone, Serialize)]
pub struct RuntimeVersion {
    pub version: String,
    pub label: String,
    pub installed: bool,
}

#[derive(Clone, Serialize)]
pub struct DownloadProgress {
    pub service: String,
    pub version: String,
    pub downloaded: u64,
    pub total: Option<u64>,
    pub percent: Option<u8>,
}

struct CatalogEntry {
    service: &'static str,
    version: &'static str,
    label: &'static str,
    urls: &'static [&'static str],
    sha256_url: Option<&'static str>,
    sha256_asset: Option<&'static str>,
}

const CATALOG: &[CatalogEntry] = &[
    CatalogEntry {
        service: "php",
        version: "8.4.1",
        label: "8.4.1",
        urls: &[
            "https://windows.php.net/downloads/releases/php-8.4.1-nts-Win32-vs17-x64.zip",
            "https://windows.php.net/downloads/releases/archives/php-8.4.1-nts-Win32-vs17-x64.zip",
        ],
        sha256_url: None,
        sha256_asset: None,
    },
    CatalogEntry {
        service: "php",
        version: "8.3.14",
        label: "8.3.14",
        urls: &[
            "https://windows.php.net/downloads/releases/php-8.3.14-nts-Win32-vs16-x64.zip",
            "https://windows.php.net/downloads/releases/archives/php-8.3.14-nts-Win32-vs16-x64.zip",
        ],
        sha256_url: None,
        sha256_asset: None,
    },
    CatalogEntry {
        service: "nodejs",
        version: "22.11.0",
        label: "22.11.0 LTS",
        urls: &["https://nodejs.org/dist/v22.11.0/node-v22.11.0-win-x64.zip"],
        sha256_url: Some("https://nodejs.org/dist/v22.11.0/SHASUMS256.txt"),
        sha256_asset: Some("node-v22.11.0-win-x64.zip"),
    },
    CatalogEntry {
        service: "nodejs",
        version: "20.11.0",
        label: "20.11.0 LTS",
        urls: &["https://nodejs.org/dist/v20.11.0/node-v20.11.0-win-x64.zip"],
        sha256_url: Some("https://nodejs.org/dist/v20.11.0/SHASUMS256.txt"),
        sha256_asset: Some("node-v20.11.0-win-x64.zip"),
    },
    CatalogEntry {
        service: "mysql",
        version: "8.4.3",
        label: "8.4.3 LTS",
        urls: &[
            "https://cdn.mysql.com/archives/mysql-8.4/mysql-8.4.3-winx64.zip",
            "https://cdn.mysql.com/Downloads/MySQL-8.4/mysql-8.4.3-winx64.zip",
        ],
        sha256_url: None,
        sha256_asset: None,
    },
    CatalogEntry {
        service: "mysql",
        version: "8.0.35",
        label: "8.0.35",
        urls: &[
            "https://cdn.mysql.com/archives/mysql-8.0/mysql-8.0.35-winx64.zip",
            "https://cdn.mysql.com/Downloads/MySQL-8.0/mysql-8.0.35-winx64.zip",
        ],
        sha256_url: None,
        sha256_asset: None,
    },
    CatalogEntry {
        service: "postgresql",
        version: "17.2",
        label: "17.2",
        urls: &["https://get.enterprisedb.com/postgresql/postgresql-17.2-1-windows-x64-binaries.zip"],
        sha256_url: None,
        sha256_asset: None,
    },
    CatalogEntry {
        service: "postgresql",
        version: "16.2",
        label: "16.2",
        urls: &["https://get.enterprisedb.com/postgresql/postgresql-16.2-1-windows-x64-binaries.zip"],
        sha256_url: None,
        sha256_asset: None,
    },
    CatalogEntry {
        service: "nginx",
        version: "1.26.2",
        label: "1.26.2",
        urls: &["https://nginx.org/download/nginx-1.26.2.zip"],
        sha256_url: None,
        sha256_asset: None,
    },
    CatalogEntry {
        service: "redis",
        version: "5.0.14.1",
        label: "5.0.14.1",
        urls: &["https://github.com/tporadowski/redis/releases/download/v5.0.14.1/Redis-x64-5.0.14.1.zip"],
        sha256_url: None,
        sha256_asset: None,
    },
];

pub fn valid_component(s: &str) -> bool {
    !s.is_empty()
        && s != "."
        && s != ".."
        && s.bytes().all(|b| b.is_ascii_alphanumeric() || b".-_".contains(&b))
}

pub fn is_installed(root: &Path, service: &str, version: &str, executable: &str) -> bool {
    if !valid_component(version) {
        return false;
    }
    let base = root.join("runtime").join(service).join(version);
    base.join(executable).is_file()
}

pub fn installed_versions(root: &Path, service: &str, executable: &str) -> Vec<String> {
    let dir = root.join("runtime").join(service);
    let Ok(entries) = fs::read_dir(dir) else {
        return Vec::new();
    };
    let mut versions = Vec::new();
    for entry in entries.flatten() {
        let Ok(ft) = entry.file_type() else { continue };
        if !ft.is_dir() {
            continue;
        }
        let Ok(name) = entry.file_name().into_string() else { continue };
        if name.starts_with(".tmp-") || !valid_component(&name) {
            continue;
        }
        if entry.path().join(executable).is_file() {
            versions.push(name);
        }
    }
    versions.sort();
    versions.reverse();
    versions
}

pub fn available_versions(root: &Path, service: &str, executable: &str) -> Vec<RuntimeVersion> {
    let installed = installed_versions(root, service, executable);
    let mut list: Vec<RuntimeVersion> = CATALOG
        .iter()
        .filter(|e| e.service == service)
        .map(|e| RuntimeVersion {
            version: e.version.to_string(),
            label: e.label.to_string(),
            installed: installed.iter().any(|v| v == e.version),
        })
        .collect();

    for ver in installed {
        if !list.iter().any(|r| r.version == ver) {
            list.push(RuntimeVersion {
                version: ver.clone(),
                label: ver,
                installed: true,
            });
        }
    }
    list
}

fn find_entry(service: &str, version: &str) -> Option<&'static CatalogEntry> {
    CATALOG
        .iter()
        .find(|e| e.service == service && e.version == version)
}

fn verify_sha256_if_available(
    client: &reqwest::blocking::Client,
    entry: &CatalogEntry,
    file_path: &Path,
) -> Result<(), String> {
    let (Some(sha_url), Some(asset_name)) = (entry.sha256_url, entry.sha256_asset) else {
        return Ok(());
    };
    let Ok(resp) = client.get(sha_url).send() else {
        return Ok(());
    };
    if !resp.status().is_success() {
        return Ok(());
    }
    let Ok(body) = resp.text() else {
        return Ok(());
    };
    let expected = body
        .lines()
        .find_map(|line| {
            let mut parts = line.split_whitespace();
            let hash = parts.next()?;
            let name = parts.next()?;
            if name == asset_name {
                Some(hash.to_ascii_lowercase())
            } else {
                None
            }
        });
    let Some(expected) = expected else {
        return Ok(());
    };
    let mut f = fs::File::open(file_path).map_err(|e| e.to_string())?;
    let mut hasher = Sha256::new();
    let mut buf = [0u8; 65536];
    loop {
        let n = f.read(&mut buf).map_err(|e| e.to_string())?;
        if n == 0 {
            break;
        }
        hasher.update(&buf[..n]);
    }
    let actual = format!("{:x}", hasher.finalize());
    if actual != expected {
        return Err(format!("SHA-256 mismatch for {asset_name}"));
    }
    Ok(())
}

fn download_file<F>(
    client: &reqwest::blocking::Client,
    urls: &[&str],
    dest: &Path,
    mut on_progress: F,
) -> Result<(), String>
where
    F: FnMut(u64, Option<u64>),
{
    let mut last_err = String::from("No download URLs configured");
    for url in urls {
        match client.get(*url).send() {
            Ok(mut resp) if resp.status().is_success() => {
                let total = resp.content_length();
                let mut file = fs::File::create(dest).map_err(|e| e.to_string())?;
                let mut downloaded: u64 = 0;
                let mut buf = [0u8; 65536];
                let mut last_pct: Option<u8> = None;
                on_progress(0, total);
                loop {
                    let n = resp.read(&mut buf).map_err(|e| e.to_string())?;
                    if n == 0 {
                        break;
                    }
                    file.write_all(&buf[..n]).map_err(|e| e.to_string())?;
                    downloaded += n as u64;
                    let pct = total.and_then(|t| {
                        if t > 0 {
                            Some(((downloaded.saturating_mul(100)) / t).min(100) as u8)
                        } else {
                            None
                        }
                    });
                    if pct != last_pct || total.is_none() {
                        last_pct = pct;
                        on_progress(downloaded, total);
                    }
                }
                file.flush().map_err(|e| e.to_string())?;
                on_progress(downloaded, total);
                return Ok(());
            }
            Ok(resp) => {
                last_err = format!("HTTP {} from {}", resp.status(), url);
            }
            Err(e) => {
                last_err = format!("{}: {}", url, e);
            }
        }
    }
    Err(last_err)
}

fn extract_zip_flattened(archive_path: &Path, stage_dir: &Path, target_dir: &Path) -> Result<(), String> {
    if stage_dir.exists() {
        fs::remove_dir_all(stage_dir).map_err(|e| e.to_string())?;
    }
    fs::create_dir_all(stage_dir).map_err(|e| e.to_string())?;

    let file = fs::File::open(archive_path).map_err(|e| e.to_string())?;
    let mut archive = ZipArchive::new(file).map_err(|e| format!("Invalid zip archive: {e}"))?;

    for i in 0..archive.len() {
        let mut entry = archive.by_index(i).map_err(|e| e.to_string())?;
        let Some(rel) = entry.enclosed_name().map(|p| p.to_path_buf()) else {
            continue;
        };
        let out_path = stage_dir.join(rel);
        if entry.is_dir() {
            fs::create_dir_all(&out_path).map_err(|e| e.to_string())?;
        } else {
            if let Some(parent) = out_path.parent() {
                fs::create_dir_all(parent).map_err(|e| e.to_string())?;
            }
            let mut out_file = fs::File::create(&out_path).map_err(|e| e.to_string())?;
            std::io::copy(&mut entry, &mut out_file).map_err(|e| e.to_string())?;
        }
    }

    let top_entries: Vec<PathBuf> = fs::read_dir(stage_dir)
        .map_err(|e| e.to_string())?
        .filter_map(|e| e.ok().map(|x| x.path()))
        .collect();
    let content_root = if top_entries.len() == 1 && top_entries[0].is_dir() {
        top_entries[0].clone()
    } else {
        stage_dir.to_path_buf()
    };

    if target_dir.exists() {
        fs::remove_dir_all(target_dir).map_err(|e| e.to_string())?;
    }
    fs::rename(&content_root, target_dir).map_err(|e| e.to_string())?;
    if stage_dir.exists() {
        let _ = fs::remove_dir_all(stage_dir);
    }
    Ok(())
}

pub fn download_and_install<F>(
    root: &Path,
    service: &str,
    version: &str,
    executable: &str,
    on_progress: F,
) -> Result<(), String>
where
    F: FnMut(u64, Option<u64>),
{
    if !valid_component(version) {
        return Err("Invalid version".into());
    }
    let entry = find_entry(service, version)
        .ok_or_else(|| format!("No download source configured for {service} {version}"))?;

    let downloads_dir = root.join("downloads");
    fs::create_dir_all(&downloads_dir).map_err(|e| e.to_string())?;
    let archive_path = downloads_dir.join(format!("{service}-{version}.zip"));

    let client = reqwest::blocking::Client::builder()
        .user_agent("Velo-Runtime-Manager/0.1")
        .timeout(Duration::from_secs(300))
        .build()
        .map_err(|e| e.to_string())?;

    download_file(&client, entry.urls, &archive_path, on_progress)?;
    if let Err(e) = verify_sha256_if_available(&client, entry, &archive_path) {
        let _ = fs::remove_file(&archive_path);
        return Err(e);
    }

    let service_runtime = root.join("runtime").join(service);
    fs::create_dir_all(&service_runtime).map_err(|e| e.to_string())?;
    let stage_dir = service_runtime.join(format!(".tmp-{version}"));
    let target_dir = service_runtime.join(version);

    extract_zip_flattened(&archive_path, &stage_dir, &target_dir)?;
    let _ = fs::remove_file(&archive_path);

    if !target_dir.join(executable).is_file() {
        return Err(format!(
            "Downloaded {service} {version}, but expected executable '{executable}' was not found"
        ));
    }
    Ok(())
}

pub fn remove_version(root: &Path, service: &str, version: &str) -> Result<(), String> {
    if !valid_component(version) {
        return Err("Invalid version".into());
    }
    let target_dir = root.join("runtime").join(service).join(version);
    if target_dir.exists() {
        fs::remove_dir_all(&target_dir).map_err(|e| e.to_string())?;
    }
    let archive_path = root.join("downloads").join(format!("{service}-{version}.zip"));
    if archive_path.exists() {
        let _ = fs::remove_file(&archive_path);
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use zip::write::SimpleFileOptions;

    #[test]
    fn catalog_contains_expected_services() {
        assert!(find_entry("php", "8.4.1").is_some());
        assert!(find_entry("nodejs", "20.11.0").is_some());
        assert!(find_entry("mysql", "8.0.35").is_some());
        assert!(find_entry("postgresql", "16.2").is_some());
    }

    #[test]
    fn extract_unwraps_single_top_dir_and_detects_installed_and_removes() {
        let tmp = tempfile::tempdir().unwrap();
        let root = tmp.path();
        let archive_path = root.join("node.zip");
        {
            let f = fs::File::create(&archive_path).unwrap();
            let mut w = zip::ZipWriter::new(f);
            w.start_file("node-v20.11.0-win-x64/node.exe", SimpleFileOptions::default())
                .unwrap();
            w.write_all(b"stub").unwrap();
            w.finish().unwrap();
        }
        let stage = root.join("runtime/nodejs/.tmp-20.11.0");
        let target = root.join("runtime/nodejs/20.11.0");
        extract_zip_flattened(&archive_path, &stage, &target).unwrap();

        assert!(is_installed(root, "nodejs", "20.11.0", "node.exe"));
        assert_eq!(
            installed_versions(root, "nodejs", "node.exe"),
            vec!["20.11.0".to_string()]
        );

        remove_version(root, "nodejs", "20.11.0").unwrap();
        assert!(!is_installed(root, "nodejs", "20.11.0", "node.exe"));
        assert!(installed_versions(root, "nodejs", "node.exe").is_empty());
    }
}
