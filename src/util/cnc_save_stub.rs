// Copyright (c) 2026 Halvor Nikolai Rusten and VERA20K contributors.
// SPDX-License-Identifier: GPL-3.0-only
// Additional GPLv3 Section 7 terms apply where applicable; see LEGAL.md.

//! The MO CnCNet client's saved-game browser reads saved games as OLE2
//! compound files. `clientdx.exe` 2.6.10.3 `SavedGameManager.ParseSaveGame`
//! (`0x2E280..0x2E2B5`) constructs an OpenMcdf `CompoundFile`, then
//! `RootStorage.GetStream("Scenario Description").GetData()` and answers
//! `Encoding.Unicode.GetString(data).TrimEnd(new char[1])`. Its `ListSaves`
//! scans `Saved Games/*.SAV` and drops a file when that parse throws.
//!
//! VERA's own snapshots are a different wire format (`util::save_codec`), so a
//! VERA save is published to the client as a small stub compound file holding
//! only the root entry and that one stream. No native game state is stored in
//! it: `app::persistence` maps the stub's name back to the VERA snapshot.

/// CFB v3 sector size (header `SectorShift=9`, `MiniSectorShift=6`).
const SECTOR_SIZE: usize = 512;
/// CFB `MiniStreamCutoffSize`; a stream of this size lives in ordinary FAT
/// sectors, so the stub needs no mini FAT and no root mini stream.
const STREAM_BYTES: usize = 4096;
const DATA_SECTORS: usize = STREAM_BYTES / SECTOR_SIZE;
const FAT_SECTOR: u32 = 0;
const DIRECTORY_SECTOR: u32 = 1;
const FIRST_DATA_SECTOR: u32 = 2;
/// The header occupies offset 0, so sector `n` lives at `SECTOR_SIZE * (n + 1)`.
const FILE_SECTORS: usize = 1 + FIRST_DATA_SECTOR as usize + DATA_SECTORS;
const FREESECT: u32 = 0xFFFF_FFFF;
const ENDOFCHAIN: u32 = 0xFFFF_FFFE;
const FATSECT: u32 = 0xFFFF_FFFD;
const NOSTREAM: u32 = 0xFFFF_FFFF;

/// The one stream the client's `ParseSaveGame` asks OpenMcdf for.
pub const SCENARIO_DESCRIPTION_STREAM: &str = "Scenario Description";

fn put_u32(buffer: &mut [u8], offset: usize, value: u32) {
    buffer[offset..offset + 4].copy_from_slice(&value.to_le_bytes());
}

fn directory_entry(name: &str, kind: u8, child: u32, start: u32, size: u64) -> [u8; 128] {
    let mut entry = [0u8; 128];
    let units: Vec<u16> = name.encode_utf16().collect();
    // A directory name holds at most 32 UTF-16 units including its terminator.
    let count = units.len().min(31);
    for (index, unit) in units[..count].iter().enumerate() {
        entry[index * 2..index * 2 + 2].copy_from_slice(&unit.to_le_bytes());
    }
    entry[64..66].copy_from_slice(&(((count + 1) * 2) as u16).to_le_bytes());
    entry[66] = kind;
    entry[67] = 1; // black: the directory's red-black tree is not used
    put_u32(&mut entry, 68, NOSTREAM);
    put_u32(&mut entry, 72, NOSTREAM);
    put_u32(&mut entry, 76, child);
    put_u32(&mut entry, 116, start);
    entry[120..128].copy_from_slice(&size.to_le_bytes());
    entry
}

/// Encode a client-readable `.SAV` stub whose `Scenario Description` is the
/// UTF-16LE `description` padded with NULs (which the client trims).
pub fn encode(description: &str) -> Vec<u8> {
    let mut stream = vec![0u8; STREAM_BYTES];
    let mut used = 0;
    for unit in description.encode_utf16() {
        // Keep the last unit NUL so `TrimEnd(new char[1])` has a terminator.
        if used + 2 >= STREAM_BYTES {
            break;
        }
        stream[used..used + 2].copy_from_slice(&unit.to_le_bytes());
        used += 2;
    }

    let mut out = vec![0u8; SECTOR_SIZE * FILE_SECTORS];

    // CFB header.
    out[0..8].copy_from_slice(&[0xD0, 0xCF, 0x11, 0xE0, 0xA1, 0xB1, 0x1A, 0xE1]);
    out[24..26].copy_from_slice(&0x003Eu16.to_le_bytes()); // minor version
    out[26..28].copy_from_slice(&3u16.to_le_bytes()); // major version (v3, 512-byte sectors)
    out[28..30].copy_from_slice(&0xFFFEu16.to_le_bytes()); // little endian
    out[30..32].copy_from_slice(&9u16.to_le_bytes()); // sector shift
    out[32..34].copy_from_slice(&6u16.to_le_bytes()); // mini sector shift
    put_u32(&mut out, 44, 1); // FAT sector count
    put_u32(&mut out, 48, DIRECTORY_SECTOR);
    put_u32(&mut out, 56, STREAM_BYTES as u32); // mini stream cutoff
    put_u32(&mut out, 60, ENDOFCHAIN); // no mini FAT
    put_u32(&mut out, 68, ENDOFCHAIN); // no DIFAT sectors
    for index in 0..109 {
        put_u32(
            &mut out,
            76 + index * 4,
            if index == 0 {
                FAT_SECTOR
            } else {
                FREESECT
            },
        );
    }

    // FAT: the FAT sector, the directory sector, then the stream's chain.
    let fat_offset = SECTOR_SIZE * (FAT_SECTOR as usize + 1);
    for index in 0..SECTOR_SIZE / 4 {
        put_u32(&mut out, fat_offset + index * 4, FREESECT);
    }
    put_u32(&mut out, fat_offset, FATSECT);
    put_u32(
        &mut out,
        fat_offset + DIRECTORY_SECTOR as usize * 4,
        ENDOFCHAIN,
    );
    for index in 0..DATA_SECTORS {
        let sector = FIRST_DATA_SECTOR as usize + index;
        let next = if index + 1 == DATA_SECTORS {
            ENDOFCHAIN
        } else {
            (sector + 1) as u32
        };
        put_u32(&mut out, fat_offset + sector * 4, next);
    }

    // Directory: root entry, the description stream, two unallocated entries.
    let dir_offset = SECTOR_SIZE * (DIRECTORY_SECTOR as usize + 1);
    let root = directory_entry("Root Entry", 5, 1, ENDOFCHAIN, 0);
    let description_stream = directory_entry(
        SCENARIO_DESCRIPTION_STREAM,
        2,
        NOSTREAM,
        FIRST_DATA_SECTOR,
        STREAM_BYTES as u64,
    );
    out[dir_offset..dir_offset + 128].copy_from_slice(&root);
    out[dir_offset + 128..dir_offset + 256].copy_from_slice(&description_stream);

    let data_offset = SECTOR_SIZE * (FIRST_DATA_SECTOR as usize + 1);
    out[data_offset..data_offset + STREAM_BYTES].copy_from_slice(&stream);
    out
}

#[cfg(all(test, tests_util))]
mod tests {
    use super::{
        DIRECTORY_SECTOR, FILE_SECTORS, FIRST_DATA_SECTOR, SECTOR_SIZE, STREAM_BYTES, encode,
    };

    fn u32_at(bytes: &[u8], offset: usize) -> u32 {
        u32::from_le_bytes(bytes[offset..offset + 4].try_into().unwrap())
    }

    /// Read the description the way `SavedGameManager.ParseSaveGame` does:
    /// OpenMcdf follows the stream's FAT chain, then Encoding.Unicode decodes
    /// the bytes and `TrimEnd(new char[1])` removes the NUL padding.
    fn client_description(bytes: &[u8]) -> String {
        assert_eq!(&bytes[..8], &[0xD0, 0xCF, 0x11, 0xE0, 0xA1, 0xB1, 0x1A, 0xE1]);
        assert_eq!(u32_at(bytes, 44), 1, "one FAT sector");
        assert_eq!(u32_at(bytes, 48), DIRECTORY_SECTOR);
        assert_eq!(u32_at(bytes, 56) as usize, STREAM_BYTES);
        assert_eq!(u32_at(bytes, 76), 0, "DIFAT[0] names the FAT sector");
        let fat = SECTOR_SIZE;
        assert_eq!(u32_at(bytes, fat), 0xFFFF_FFFD, "FAT sector marks itself");
        let dir = SECTOR_SIZE * (DIRECTORY_SECTOR as usize + 1);
        let root_name_len = u16::from_le_bytes(bytes[dir + 64..dir + 66].try_into().unwrap());
        assert_eq!(root_name_len, 22);
        assert_eq!(bytes[dir + 66], 5, "root storage");
        assert_eq!(u32_at(bytes, dir + 76), 1, "root's first child");
        let stream = dir + 128;
        let name_len = u16::from_le_bytes(bytes[stream + 64..stream + 66].try_into().unwrap()) as usize;
        let name: String = String::from_utf16_lossy(
            &bytes[stream..stream + name_len - 2]
                .chunks_exact(2)
                .map(|pair| u16::from_le_bytes([pair[0], pair[1]]))
                .collect::<Vec<_>>(),
        );
        assert_eq!(name, super::SCENARIO_DESCRIPTION_STREAM);
        assert_eq!(bytes[stream + 66], 2, "stream object");
        assert_eq!(u32_at(bytes, stream + 116), FIRST_DATA_SECTOR);
        assert_eq!(
            u64::from_le_bytes(bytes[stream + 120..stream + 128].try_into().unwrap()),
            STREAM_BYTES as u64
        );

        // Follow the FAT chain from the stream's first sector.
        let mut data = Vec::new();
        let mut sector = FIRST_DATA_SECTOR;
        while sector != 0xFFFF_FFFE {
            let offset = SECTOR_SIZE * (sector as usize + 1);
            data.extend_from_slice(&bytes[offset..offset + SECTOR_SIZE]);
            sector = u32_at(bytes, fat + sector as usize * 4);
        }
        assert_eq!(data.len(), STREAM_BYTES);
        let units: Vec<u16> = data
            .chunks_exact(2)
            .map(|pair| u16::from_le_bytes([pair[0], pair[1]]))
            .take_while(|unit| *unit != 0)
            .collect();
        String::from_utf16_lossy(&units)
    }

    #[test]
    fn a_stub_carries_a_description_the_client_browser_can_parse() {
        let bytes = encode("遭遇战游戏 A");
        assert_eq!(bytes.len(), SECTOR_SIZE * FILE_SECTORS);
        assert_eq!(client_description(&bytes), "遭遇战游戏 A");
    }

    #[test]
    fn the_stub_keeps_a_plain_ascii_description_and_its_terminator() {
        let bytes = encode("Northern ridge");
        assert_eq!(client_description(&bytes), "Northern ridge");
        let data_offset = SECTOR_SIZE * (FIRST_DATA_SECTOR as usize + 1);
        assert_eq!(
            &bytes[data_offset + 28..data_offset + 32],
            &[0, 0, 0, 0],
            "NUL padding survives for TrimEnd"
        );
    }
}
