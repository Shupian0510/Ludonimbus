use std::path::Path;
pub fn atomic_write(path: &Path, bytes: &[u8]) -> anyhow::Result<()> {
    crate::world::replace(path, bytes)
}
