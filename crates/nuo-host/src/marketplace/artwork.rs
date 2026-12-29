//! An optional signed image pack accompanies a single exact catalog. Its
//! contents can decorate a listing but never participate in installation.
use super::*;
use base64::{Engine, engine::general_purpose::STANDARD};
use image::{DynamicImage, ImageDecoder, Limits, codecs::png::PngDecoder};
use ring::signature::{ED25519, UnparsedPublicKey};
use std::{collections::HashMap, io::Cursor};

const MAX_PACK: usize = 2 * 1024 * 1024;
const MAX_ICON: usize = 64 * 1024;
pub const EDGE: u32 = 128;

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Pack {
    schema: u8,
    catalog_sha256: String,
    icons: HashMap<String, String>,
}

pub struct Artwork {
    pub catalog_sha256: String,
    pub pixels: HashMap<String, Vec<u8>>,
}

impl std::fmt::Debug for Artwork {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Artwork")
            .field("count", &self.pixels.len())
            .finish()
    }
}

fn pixels(bytes: &[u8]) -> Option<Vec<u8>> {
    // Enforce the dimensions and pixel format before any decoder allocation.
    if bytes.len() > MAX_ICON
        || !bytes.starts_with(b"\x89PNG\r\n\x1a\n\0\0\0\rIHDR\0\0\0\x80\0\0\0\x80\x08\x06\0\0\0")
    {
        return None;
    }
    // Permit only the required PNG chunks, even for a bundled package.
    // The decoder verifies the checksums of the header and image data.
    let mut chunks = bytes
        .get(33..)?
        .strip_suffix(b"\0\0\0\0IEND\xaeB\x60\x82")?;
    while !chunks.is_empty() {
        let size = u32::from_be_bytes(chunks.get(..4)?.try_into().ok()?) as usize;
        if chunks.get(4..8)? != b"IDAT" {
            return None;
        }
        chunks = chunks.get(size.checked_add(12)?..)?;
    }
    let mut limits = Limits::default();
    limits.max_image_width = Some(EDGE);
    limits.max_image_height = Some(EDGE);
    limits.max_alloc = Some(1024 * 1024);
    let decoder = PngDecoder::with_limits(Cursor::new(bytes), limits).ok()?;
    if decoder.is_apng().ok()? || decoder.dimensions() != (EDGE, EDGE) {
        return None;
    }
    let mut rgba = DynamicImage::from_decoder(decoder)
        .ok()?
        .into_rgba8()
        .into_raw();
    // Optics samples premultiplied colors.
    for pixel in rgba.as_chunks_mut::<4>().0 {
        let alpha = u16::from(pixel[3]);
        for channel in &mut pixel[..3] {
            *channel = ((u16::from(*channel) * alpha + 127) / 255) as u8;
        }
    }
    Some(rgba)
}

/// Connections can show local icons even when the marketplace is offline.
/// Never refresh the catalog or start a download just to draw account rows.
pub async fn cached(store: &Store) -> Option<Artwork> {
    let catalog = store.read(false).await.ok()?;
    if catalog.expires == 0 {
        return catalog.artwork_in(store).await;
    }
    let registry = store.online.as_ref()?;
    let bytes = regular_file(&registry.state.join("icons.pack"), MAX_PACK).ok()?;
    catalog.signed_artwork(&bytes, &registry.key)
}

impl Catalog {
    pub(super) fn signed_artwork(&self, bytes: &[u8], key: &[u8; 32]) -> Option<Artwork> {
        if bytes.len() > MAX_PACK {
            return None;
        }
        let (signature, body) = bytes.split_at_checked(64)?;
        UnparsedPublicKey::new(&ED25519, key)
            .verify(body, signature)
            .ok()?;
        let pack: Pack = serde_json::from_slice(body).ok()?;
        if pack.schema != 1
            || pack.catalog_sha256 != self.index_digest
            || pack.icons.len() > self.entries.len()
        {
            return None;
        }
        let mut icons = HashMap::new();
        for (id, encoded) in pack.icons {
            if !self.entries.iter().any(|entry| entry.id == id)
                || encoded.len() > MAX_ICON.div_ceil(3) * 4
            {
                return None;
            }
            icons.insert(id, pixels(&STANDARD.decode(encoded).ok()?)?);
        }
        Some(Artwork {
            catalog_sha256: pack.catalog_sha256,
            pixels: icons,
        })
    }

    async fn registry_artwork(&self, registry: &online::Registry) -> Option<Artwork> {
        let cache = registry.state.join("icons.pack");
        if let Ok(bytes) = regular_file(&cache, MAX_PACK)
            && let Some(icons) = self.signed_artwork(&bytes, &registry.key)
        {
            return Some(icons);
        }
        let bytes = registry.get("icons.pack", MAX_PACK).await.ok()?;
        let icons = self.signed_artwork(&bytes, &registry.key)?;
        if safe_directory(&registry.state) {
            let _ = crate::fsutil::atomic_write_bytes(&cache, &bytes);
        }
        Some(icons)
    }

    pub async fn artwork_in(&self, store: &Store) -> Option<Artwork> {
        if self.expires != 0 {
            return self.registry_artwork(store.online.as_ref()?).await;
        }
        // Offline distributions may declare icon.png as a pinned package file.
        let objects = store.bundle.join("objects");
        if !safe_directory(&objects) {
            return None;
        }
        let icons = self
            .entries
            .iter()
            .filter_map(|entry| {
                let image = entry
                    .files
                    .iter()
                    .find(|f| f.path == package::PACKAGE_ICON && f.size <= MAX_ICON)?;
                // A catalog file name alone does not opt the extension into an icon.
                let manifest = entry
                    .files
                    .iter()
                    .find(|f| f.path == entry.kind.manifest())?;
                entry
                    .verify_manifest(&manifest.bundled_bytes(&objects).ok()?)
                    .ok()?;
                let tile = pixels(&image.bundled_bytes(&objects).ok()?)?;
                Some((entry.id.clone(), tile))
            })
            .collect();
        Some(Artwork {
            catalog_sha256: self.index_digest.clone(),
            pixels: icons,
        })
    }
}
