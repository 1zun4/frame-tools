use std::fs;
use std::path::Path;

use anyhow::Result;

use crate::frame;

/// @agent claude-opus-5-5
pub fn replace_x64(instance: &Path) -> Result<bool> {
    let dll = instance.join("Libs/Native/yoga.dll");
    if !fs::read(&dll).is_ok_and(|bytes| is_x64(&bytes)) {
        return Ok(false);
    }
    fs::copy(frame::release_asset("yoga-arm64.dll")?, &dll)?;
    Ok(true)
}

/// @agent claude-opus-5-5
fn is_x64(pe: &[u8]) -> bool {
    pe.get(0x3c..0x40)
        .and_then(|offset| usize::try_from(u32::from_le_bytes(offset.try_into().ok()?)).ok())
        .and_then(|offset| pe.get(offset + 4..offset + 6))
        == Some(&[0x64, 0x86][..])
}

#[cfg(test)]
mod tests {
    use super::is_x64;

    fn pe(machine: [u8; 2]) -> Vec<u8> {
        let mut bytes = vec![0; 0x48];
        bytes[0x3c] = 0x40;
        bytes[0x44..0x46].copy_from_slice(&machine);
        bytes
    }

    #[test]
    fn tells_x64_from_arm64() {
        assert!(is_x64(&pe([0x64, 0x86])));
        assert!(!is_x64(&pe([0x64, 0xaa])));
        assert!(!is_x64(&[0; 0x30]));
    }
}
