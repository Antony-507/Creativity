//! Asset pipeline for images (plan §12.6):
//! export → validate → hash → resolve owner → upload → poll operation →
//! assign ID → record link. A link is reused only when hash, asset type and
//! owner all match.

use creativity_document::{AssetLink, Project};
use serde::Deserialize;
use sha2::{Digest, Sha256};
use std::path::Path;
use std::time::{Duration, SystemTime, UNIX_EPOCH};

pub mod catalog;
pub mod png;
pub mod relocate;

pub use catalog::{usages, AssetRecord, Catalog};
pub use relocate::{all_references, broken, move_file, references, relocate, repair, retarget, Broken, Reference, RelocateReport};

pub const MAX_IMAGE_BYTES: usize = 20 * 1024 * 1024;
const CRED_SERVICE: &str = "Creativity";
const CRED_USER: &str = "roblox-open-cloud";

pub fn sha256_hex(bytes: &[u8]) -> String {
    hex::encode(Sha256::digest(bytes))
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Owner {
    User(u64),
    Group(u64),
}

impl Owner {
    pub fn key(&self) -> String {
        match self {
            Owner::User(id) => format!("user:{id}"),
            Owner::Group(id) => format!("group:{id}"),
        }
    }
    pub fn parse(s: &str) -> Option<Self> {
        let (kind, id) = s.split_once(':')?;
        let id = id.parse().ok()?;
        match kind {
            "user" => Some(Owner::User(id)),
            "group" => Some(Owner::Group(id)),
            _ => None,
        }
    }
}

/// Image formats accepted for upload, detected from magic bytes (the file
/// extension is not trusted).
pub fn detect_image(bytes: &[u8]) -> Option<&'static str> {
    if bytes.starts_with(&[0x89, b'P', b'N', b'G', 0x0D, 0x0A, 0x1A, 0x0A]) {
        Some("image/png")
    } else if bytes.starts_with(&[0xFF, 0xD8, 0xFF]) {
        Some("image/jpeg")
    } else {
        None
    }
}

/// API key: `CREATIVITY_ROBLOX_API_KEY` if set, else the OS credential store
/// (Windows Credential Manager). Keys are never written to project files.
pub fn api_key() -> Option<String> {
    if let Ok(k) = std::env::var("CREATIVITY_ROBLOX_API_KEY") {
        if !k.trim().is_empty() {
            return Some(k.trim().to_string());
        }
    }
    #[cfg(windows)]
    {
        if let Ok(e) = keyring::Entry::new(CRED_SERVICE, CRED_USER) {
            if let Ok(k) = e.get_password() {
                return Some(k);
            }
        }
    }
    None
}

/// Store the API key in the OS credential store (Windows only for now).
pub fn store_api_key(key: &str) -> Result<(), String> {
    #[cfg(windows)]
    {
        let e = keyring::Entry::new(CRED_SERVICE, CRED_USER).map_err(|e| e.to_string())?;
        e.set_password(key).map_err(|e| e.to_string())
    }
    #[cfg(not(windows))]
    {
        let _ = (key, CRED_SERVICE, CRED_USER);
        Err(
            "el almacén seguro solo está implementado en Windows; usa CREATIVITY_ROBLOX_API_KEY"
                .into(),
        )
    }
}

#[derive(Debug, Deserialize)]
struct Operation {
    path: Option<String>,
    #[serde(default)]
    done: bool,
    response: Option<serde_json::Value>,
}

#[derive(Debug)]
pub enum UploadOutcome {
    /// Reused an existing link (same hash, type and owner).
    Cached(AssetLink),
    Uploaded(AssetLink),
}

impl UploadOutcome {
    pub fn link(&self) -> &AssetLink {
        match self {
            UploadOutcome::Cached(l) | UploadOutcome::Uploaded(l) => l,
        }
    }
}

/// Upload an image through Open Cloud (`assets/v1`) or reuse a previous
/// upload. The type is `Image`, whose ID goes straight into texture
/// properties; projects from earlier phases may still hold `Decal` links.
pub fn upload_image(
    project: &Project,
    rel_path: &str,
    owner: &Owner,
    api_key: &str,
    display_name: &str,
) -> Result<UploadOutcome, String> {
    let path = project.resolve(rel_path).map_err(|e| e.to_string())?;
    let bytes = std::fs::read(&path).map_err(|e| format!("{}: {e}", path.display()))?;
    if bytes.len() > MAX_IMAGE_BYTES {
        return Err(format!(
            "la imagen supera {} MB",
            MAX_IMAGE_BYTES / 1024 / 1024
        ));
    }
    let mime = detect_image(&bytes).ok_or("formato no admitido (solo PNG o JPEG)")?;
    let hash = sha256_hex(&bytes);
    let catalog = Catalog::open(project)?;
    catalog.register(project, rel_path)?;
    for kind in ["Image", "Decal"] {
        if let Some(l) = catalog.link(&hash, kind, &owner.key())? {
            return Ok(UploadOutcome::Cached(l));
        }
    }
    upload(
        &catalog,
        rel_path,
        &bytes,
        "Image",
        mime,
        owner,
        api_key,
        display_name,
    )
}

/// Upload a GLB as a `Model`. Open Cloud has no mesh type: the mesh ids inside
/// are read afterwards from Studio.
pub fn upload_model(
    project: &Project,
    rel_path: &str,
    owner: &Owner,
    api_key: &str,
    display_name: &str,
) -> Result<UploadOutcome, String> {
    let path = project.resolve(rel_path).map_err(|e| e.to_string())?;
    let bytes = std::fs::read(&path).map_err(|e| format!("{}: {e}", path.display()))?;
    if !bytes.starts_with(b"glTF") {
        return Err("solo se suben modelos .glb".into());
    }
    if bytes.len() > MAX_IMAGE_BYTES {
        return Err(format!(
            "el modelo supera {} MB",
            MAX_IMAGE_BYTES / 1024 / 1024
        ));
    }
    let catalog = Catalog::open(project)?;
    if let Some(l) = catalog.link(&sha256_hex(&bytes), "Model", &owner.key())? {
        return Ok(UploadOutcome::Cached(l));
    }
    upload(
        &catalog,
        rel_path,
        &bytes,
        "Model",
        "model/gltf-binary",
        owner,
        api_key,
        display_name,
    )
}

#[allow(clippy::too_many_arguments)]
fn upload(
    catalog: &Catalog,
    rel_path: &str,
    bytes: &[u8],
    kind: &str,
    mime: &str,
    owner: &Owner,
    api_key: &str,
    display_name: &str,
) -> Result<UploadOutcome, String> {
    let creator = match owner {
        Owner::User(id) => serde_json::json!({ "userId": id.to_string() }),
        Owner::Group(id) => serde_json::json!({ "groupId": id.to_string() }),
    };
    let request = serde_json::json!({
        "assetType": kind,
        "displayName": display_name.chars().take(50).collect::<String>(),
        "description": "Subido desde Creativity",
        "creationContext": { "creator": creator },
    });
    let file_name = Path::new(rel_path)
        .file_name()
        .and_then(|n| n.to_str())
        .unwrap_or("image.png");
    let (content_type, body) = multipart(&request.to_string(), file_name, mime, bytes);
    let op: Operation = ureq::post("https://apis.roblox.com/assets/v1/assets")
        .set("x-api-key", api_key)
        .set("Content-Type", &content_type)
        .send_bytes(&body)
        .map_err(http_err)?
        .into_json()
        .map_err(|e| e.to_string())?;
    let asset_id = wait_operation(op, api_key)?;
    let link = AssetLink {
        source_hash: sha256_hex(bytes),
        asset_type: kind.into(),
        owner: owner.key(),
        asset_id,
        local_path: rel_path.to_string(),
        uploaded_at_unix: SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .map(|d| d.as_secs())
            .unwrap_or(0),
    };
    catalog.put_link(&link)?;
    Ok(UploadOutcome::Uploaded(link))
}

fn http_err(e: ureq::Error) -> String {
    match e {
        ureq::Error::Status(code, r) => {
            let body = r.into_string().unwrap_or_default();
            let hint = match code {
                401 | 403 => {
                    " (revisa la API key, sus permisos asset:read/asset:write y el propietario)"
                }
                429 => " (límite de solicitudes; reintenta más tarde)",
                _ => "",
            };
            format!(
                "Open Cloud respondió {code}{hint}: {}",
                body.chars().take(300).collect::<String>()
            )
        }
        other => other.to_string(),
    }
}

fn wait_operation(mut op: Operation, api_key: &str) -> Result<u64, String> {
    for attempt in 0..30 {
        if op.done {
            let id = op
                .response
                .as_ref()
                .and_then(|r| r.get("assetId"))
                .and_then(|v| {
                    v.as_str()
                        .and_then(|s| s.parse().ok())
                        .or_else(|| v.as_u64())
                })
                .ok_or("la operación terminó sin assetId (¿moderación pendiente o rechazada?)")?;
            return Ok(id);
        }
        let path = op.path.clone().ok_or("respuesta sin ruta de operación")?;
        std::thread::sleep(Duration::from_millis(500 + attempt * 250));
        op = ureq::get(&format!("https://apis.roblox.com/assets/v1/{path}"))
            .set("x-api-key", api_key)
            .call()
            .map_err(http_err)?
            .into_json()
            .map_err(|e| e.to_string())?;
    }
    Err("la operación de subida no terminó a tiempo; vuelve a consultar más tarde".into())
}

fn multipart(request_json: &str, file_name: &str, mime: &str, bytes: &[u8]) -> (String, Vec<u8>) {
    let boundary = format!("creativity-{}", uuid::Uuid::new_v4().simple());
    let safe_name: String = file_name
        .chars()
        .filter(|c| c.is_ascii_alphanumeric() || matches!(c, '.' | '-' | '_'))
        .collect();
    let mut body = Vec::with_capacity(bytes.len() + 1024);
    body.extend_from_slice(format!("--{boundary}\r\nContent-Disposition: form-data; name=\"request\"\r\nContent-Type: application/json\r\n\r\n{request_json}\r\n").as_bytes());
    body.extend_from_slice(format!("--{boundary}\r\nContent-Disposition: form-data; name=\"fileContent\"; filename=\"{safe_name}\"\r\nContent-Type: {mime}\r\n\r\n").as_bytes());
    body.extend_from_slice(bytes);
    body.extend_from_slice(format!("\r\n--{boundary}--\r\n").as_bytes());
    (format!("multipart/form-data; boundary={boundary}"), body)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn detects_formats_by_content() {
        assert_eq!(
            detect_image(&[0x89, b'P', b'N', b'G', 0x0D, 0x0A, 0x1A, 0x0A, 0]),
            Some("image/png")
        );
        assert_eq!(detect_image(&[0xFF, 0xD8, 0xFF, 0xE0]), Some("image/jpeg"));
        assert_eq!(detect_image(b"<svg"), None);
    }

    #[test]
    fn owner_keys() {
        assert_eq!(Owner::parse("user:42"), Some(Owner::User(42)));
        assert_eq!(Owner::parse("group:7").unwrap().key(), "group:7");
        assert_eq!(Owner::parse("x:1"), None);
    }

    #[test]
    fn cached_link_requires_same_owner() {
        let dir = std::env::temp_dir().join(format!("crt-assets-{}", uuid::Uuid::new_v4()));
        let p = Project::create(&dir, "A").unwrap();
        let png = [0x89, b'P', b'N', b'G', 0x0D, 0x0A, 0x1A, 0x0A, 1, 2, 3];
        std::fs::write(dir.join("assets/originals/a.png"), png).unwrap();
        let link = AssetLink {
            source_hash: sha256_hex(&png),
            asset_type: "Decal".into(),
            owner: "user:1".into(),
            asset_id: 99,
            local_path: "assets/originals/a.png".into(),
            uploaded_at_unix: 0,
        };
        p.save_links(&[link]).unwrap();
        let r = upload_image(&p, "assets/originals/a.png", &Owner::User(1), "unused", "a").unwrap();
        assert!(matches!(r, UploadOutcome::Cached(ref l) if l.asset_id == 99));
        std::fs::remove_dir_all(dir).ok();
    }

    #[test]
    fn multipart_shape() {
        let (ct, body) = multipart("{}", "a b.png", "image/png", b"DATA");
        assert!(ct.starts_with("multipart/form-data; boundary=creativity-"));
        let s = String::from_utf8_lossy(&body);
        assert!(s.contains("name=\"request\""));
        assert!(s.contains("filename=\"ab.png\""));
        assert!(s.contains("DATA"));
    }
}
