//! A texture belongs to the storage of a string array, not to the BASIC
//! name used to reach it. This also covers SUB aliases and shadowed LOCALs.
use super::{BasicResult, CachedTexture, FastHashMap, Graphics, SpriteImage};
use std::ops::{Deref, DerefMut};

const MAX_BYTES: usize = 32 * 1024 * 1024;
const MAX_ENTRIES: usize = 1024;

// Keep the same inline footprint as Vec<String>. No cache is allocated
// until a cell is actually used as an image.
#[derive(Debug)]
pub(super) struct StringArray {
    cells: Box<[String]>,
    images: Option<Box<ImageCache>>,
}

#[derive(Debug, Default)]
struct ImageCache {
    textures: FastHashMap<usize, CachedCell>,
    sprites: FastHashMap<usize, SpriteImage>,
    dimensions: FastHashMap<usize, (usize, usize)>,
    bytes: usize,
}

impl ImageCache {
    fn fits(&self, size: usize) -> bool {
        self.textures.len() + self.sprites.len() < MAX_ENTRIES && size <= MAX_BYTES - self.bytes
    }
}

#[derive(Debug)]
struct CachedCell {
    image: CachedTexture,
    // Reserve room only when a draw first requests mipmapping. A pyramid
    // can then appear lazily or change key without invalidating the budget.
    mip_bytes: Option<usize>,
    mesh_mask: bool,
}

impl CachedCell {
    fn bytes(&self) -> usize {
        let plane = self.image.texture.storage_bytes() + self.mip_bytes.unwrap_or_default();
        // Both views can lazily build a pyramid after MIPMAP is enabled.
        if self.mesh_mask {
            2 * plane
        } else {
            plane
        }
    }
}

impl StringArray {
    pub(super) fn set(&mut self, index: usize, value: String) {
        if let Some(cache) = &mut self.images {
            cache.dimensions.remove(&index);
            if let Some(old) = cache.textures.remove(&index) {
                cache.bytes -= old.bytes();
            }
            if let Some(old) = cache.sprites.remove(&index) {
                cache.bytes -= old.storage_bytes();
            }
        }
        self.cells[index] = value;
    }

    pub(super) fn clear_image_cache(&mut self) {
        self.images = None;
    }

    pub(super) fn image_dimensions(&mut self, index: usize) -> BasicResult<(usize, usize)> {
        if let Some(size) = self.images.as_ref().and_then(|c| c.dimensions.get(&index)) {
            return Ok(*size);
        }
        let size = Graphics::image_dimensions(&self.cells[index])?;
        let cache = self.images.get_or_insert_with(Default::default);
        if cache.dimensions.len() < MAX_ENTRIES {
            cache.dimensions.insert(index, size);
        }
        Ok(size)
    }

    pub(super) fn sprite(&mut self, index: usize) -> BasicResult<SpriteImage> {
        if let Some(sprite) = self.images.as_ref().and_then(|c| c.sprites.get(&index)) {
            return Ok(sprite.clone());
        }
        let sprite = SpriteImage::decode(&self.cells[index])?;
        let size = sprite.storage_bytes();
        let cache = self.images.get_or_insert_with(Default::default);
        if cache.fits(size) {
            cache.sprites.insert(index, sprite.clone());
            cache.bytes += size;
        }
        Ok(sprite)
    }

    pub(super) fn texture(
        &mut self,
        index: usize,
        mesh: bool,
        mipmap: bool,
    ) -> BasicResult<CachedTexture> {
        // A large collection of one-off frames must not keep an unbounded
        // second decoded copy. Leave the hot entries intact at capacity.
        if let Some(cache) = &mut self.images {
            if let Some(cell) = cache.textures.get_mut(&index) {
                let image = cell.image.clone();
                if (mipmap && cell.mip_bytes.is_none())
                    || (mesh && image.is_rgba() && !cell.mesh_mask)
                {
                    let before = cell.bytes();
                    cell.mesh_mask |= mesh && image.is_rgba();
                    if mipmap && cell.mip_bytes.is_none() {
                        cell.mip_bytes = Some(image.texture.mipmap_bytes());
                    }
                    let extra = cell.bytes() - before;
                    if extra <= MAX_BYTES - cache.bytes {
                        cache.bytes += extra;
                    } else {
                        cache.bytes -= before;
                        cache.textures.remove(&index);
                    }
                }
                return Ok(image);
            }
        }
        let entry = CachedTexture::decode(&self.cells[index])?;
        let cell = CachedCell {
            mip_bytes: mipmap.then(|| entry.texture.mipmap_bytes()),
            mesh_mask: mesh && entry.is_rgba(),
            image: entry.clone(),
        };
        let size = cell.bytes();
        if size <= MAX_BYTES {
            let cache = self.images.get_or_insert_with(Default::default);
            if cache.fits(size) {
                cache.bytes += size;
                cache.textures.insert(index, cell);
            }
        }
        Ok(entry)
    }
}

impl From<Vec<String>> for StringArray {
    fn from(values: Vec<String>) -> Self {
        Self {
            cells: values.into_boxed_slice(),
            images: None,
        }
    }
}

impl Clone for StringArray {
    fn clone(&self) -> Self {
        // MAT copies and debugger snapshots copy only the BASIC values.
        Self {
            cells: self.cells.clone(),
            images: None,
        }
    }
}

impl Deref for StringArray {
    type Target = [String];

    fn deref(&self) -> &Self::Target {
        &self.cells
    }
}

impl DerefMut for StringArray {
    fn deref_mut(&mut self) -> &mut Self::Target {
        // A bulk update (MAT fill, slice, concatenation) may touch any cell.
        self.clear_image_cache();
        &mut self.cells
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::rc::Rc;

    #[test]
    fn sprites_and_textures_share_the_array_budget_and_invalidation() {
        let mut cells = StringArray::from(vec!["1x1:ff0000".to_owned(); MAX_ENTRIES + 1]);
        cells.texture(0, false, false).unwrap();
        for index in 0..=MAX_ENTRIES {
            cells.sprite(index).unwrap();
        }
        let cache = cells.images.as_ref().unwrap();
        assert_eq!(cache.sprites.len(), MAX_ENTRIES - 1);
        assert_eq!(cache.bytes, 4 * MAX_ENTRIES);
        assert!(!cache.sprites.contains_key(&MAX_ENTRIES));
        cells.set(0, "1x1@RGBA:0000ff80".into());
        assert_eq!(cells.images.as_ref().unwrap().bytes, 4 * (MAX_ENTRIES - 2));
        cells.sprite(0).unwrap();
        assert!(cells.texture(0, false, false).unwrap().is_rgba());
        cells.images.as_mut().unwrap().bytes = MAX_BYTES;
        cells.sprite(MAX_ENTRIES).unwrap();
        assert!(!cells
            .images
            .as_ref()
            .unwrap()
            .sprites
            .contains_key(&MAX_ENTRIES));
        cells.fill(String::new());
        assert!(cells.images.is_none());
    }

    #[test]
    fn only_mipmapped_cells_reserve_extra_bytes_and_the_budget_stays_bounded() {
        let mut cells = StringArray::from(vec![
            "3x2:000000000000000000000000000000000000"
                .to_owned();
            3
        ]);
        let original = cells.texture(0, false, false).unwrap();
        assert_eq!(cells.images.as_ref().unwrap().bytes, 24);
        for mipmap in [true, false, true] {
            let cached = cells.texture(0, false, mipmap).unwrap();
            assert!(Rc::ptr_eq(&cached.texture, &original.texture));
            assert_eq!(cells.images.as_ref().unwrap().bytes, 28);
        }
        cells.texture(1, false, true).unwrap();
        assert_eq!(cells.images.as_ref().unwrap().bytes, 56);
        cells.set(0, String::new());
        assert_eq!(cells.images.as_ref().unwrap().bytes, 28);
        cells.texture(2, false, false).unwrap();
        cells.images.as_mut().unwrap().bytes = MAX_BYTES;
        cells.texture(2, false, true).unwrap();
        let cache = cells.images.as_ref().unwrap();
        assert_eq!(cache.bytes, MAX_BYTES - 24);
        assert!(cache.textures.contains_key(&1));
        assert!(!cache.textures.contains_key(&2));
    }

    #[test]
    fn image_cache_stays_bounded_and_frees_replaced_cells() {
        let mut cells = StringArray::from(vec!["1x1:ff0000".to_owned(); MAX_ENTRIES + 1]);
        let first = cells.texture(0, false, false).unwrap();
        for index in 0..=MAX_ENTRIES {
            assert_eq!(cells.image_dimensions(index).unwrap(), (1, 1));
            cells.texture(index, false, false).unwrap();
        }
        let cache = cells.images.as_ref().unwrap();
        assert_eq!(cache.textures.len(), MAX_ENTRIES);
        assert_eq!(cache.dimensions.len(), MAX_ENTRIES);
        assert_eq!(cache.bytes, 4 * MAX_ENTRIES);
        assert!(!cache.textures.contains_key(&MAX_ENTRIES));
        assert!(Rc::ptr_eq(
            &first.texture,
            &cells.texture(0, false, false).unwrap().texture
        ));
        assert!(cells.clone().images.is_none());

        cells.set(0, "1x2:0000ff00ff00".into());
        assert_eq!(cells.images.as_ref().unwrap().bytes, 4 * (MAX_ENTRIES - 1));
        assert_eq!(cells.image_dimensions(0).unwrap(), (1, 2));
        cells.texture(0, false, false).unwrap();
        assert_eq!(cells.images.as_ref().unwrap().bytes, 4 * (MAX_ENTRIES + 1));
        cells.fill(String::new());
        assert!(cells.images.is_none());
    }

    #[test]
    fn rgba_mesh_mask_and_both_pyramids_count_towards_the_cache_budget() {
        let mut cells = StringArray::from(vec!["2x2@RGBA:ff00ff0000ffff80ffff0040ff0000ff".into()]);
        cells.texture(0, false, false).unwrap();
        assert_eq!(cells.images.as_ref().unwrap().bytes, 16);
        cells.texture(0, true, false).unwrap().mesh();
        assert_eq!(cells.images.as_ref().unwrap().bytes, 32);
        cells.texture(0, false, true).unwrap();
        assert_eq!(cells.images.as_ref().unwrap().bytes, 40);
        cells.texture(0, true, true).unwrap().mesh();
        assert_eq!(cells.images.as_ref().unwrap().bytes, 40);
        cells.set(0, String::new());
        assert_eq!(cells.images.as_ref().unwrap().bytes, 0);
    }
}
