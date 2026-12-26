// SPDX-License-Identifier: GPL-3.0-or-later
//! Adresse und Schlüssel von Immich auf der Platte. Windows verschlüsselt beides so, dass nur dieser Benutzer auf diesem PC es wieder lesen kann.
use crate::work::{load, save};
use alloc::{string::ToString, vec::Vec};
use core::ptr::{null, null_mut};
use mediathek::immich::{wipe, Address, Secret};

#[repr(C)]
struct Blob {
    size: u32,
    data: *mut u8,
}
#[bridge::import]
#[link(name = "crypt32", kind = "raw-dylib")]
extern "system" {
    fn CryptProtectData(data: *const Blob, about: *const u16, more: *const Blob, _: u64, _: u64, flags: u32, out: *mut Blob) -> i32;
    fn CryptUnprotectData(data: *const Blob, about: *mut *mut u16, more: *const Blob, _: u64, _: u64, flags: u32, out: *mut Blob) -> i32;
}
#[bridge::import]
#[link(name = "kernel32", kind = "raw-dylib")]
extern "system" {
    fn LocalFree(memory: *mut u8) -> u64;
}
/// Ohne Rückfrage auf dem Bildschirm
const QUIET: u32 = 1;

/// Nimmt mit, was Windows geliefert hat, und überschreibt dessen Speicher.
unsafe fn taken(good: i32, out: Blob) -> Option<Vec<u8>> {
    if good == 0 || out.data.is_null() {
        return None;
    }
    let data = core::slice::from_raw_parts_mut(out.data, out.size as usize);
    let own = data.to_vec();
    wipe(data);
    LocalFree(out.data);
    Some(own)
}
unsafe fn lock(data: &[u8]) -> Option<Vec<u8>> {
    let mut out = Blob { size: 0, data: null_mut() };
    let good = CryptProtectData(&Blob { size: data.len() as u32, data: data.as_ptr().cast_mut() }, null(), null(), 0, 0, QUIET, &mut out);
    taken(good, out)
}
unsafe fn unlock(data: &[u8]) -> Option<Vec<u8>> {
    let mut out = Blob { size: 0, data: null_mut() };
    let good = CryptUnprotectData(&Blob { size: data.len() as u32, data: data.as_ptr().cast_mut() }, null_mut(), null(), 0, 0, QUIET, &mut out);
    taken(good, out)
}
pub unsafe fn keep(path: &[u16], address: &Address, key: &Secret) -> bool {
    let address = address.to_string();
    let mut plain = Vec::with_capacity(address.len() + 1 + key.bytes().len());
    plain.extend_from_slice(address.as_bytes());
    plain.push(b'\n');
    plain.extend_from_slice(key.bytes());
    let locked = lock(&plain);
    wipe(&mut plain);
    locked.is_some_and(|locked| save(path, &locked, false))
}
/// `None`, wenn es nichts gibt oder ein anderer Benutzer es verschlüsselt hat
pub unsafe fn find(path: &[u16]) -> Option<(Address, Secret)> {
    let mut plain = unlock(&load(path, 1 << 16)?)?;
    let found = core::str::from_utf8(&plain).ok().and_then(|text| {
        let (address, key) = text.split_once('\n')?;
        Some((Address::read(address)?, Secret::new(key)?))
    });
    wipe(&mut plain);
    found
}
