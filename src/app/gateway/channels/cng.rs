//! Wire compatibility with Tencent's image CDN. Use Windows CNG for all primitives.
use super::{Error, Guard, Result, media::Payload};
use std::ptr;
use windows_sys::Win32::Security::Cryptography::*;

fn check(status: i32) -> Result<()> {
    if status < 0 {
        Err(Error::Media)
    } else {
        Ok(())
    }
}

struct Algorithm(BCRYPT_ALG_HANDLE);
impl Algorithm {
    fn open(name: windows_sys::core::PCWSTR) -> Result<Self> {
        let mut handle = ptr::null_mut();
        // SAFETY: only called with NUL-terminated algorithm names below.
        unsafe {
            check(BCryptOpenAlgorithmProvider(
                &mut handle,
                name,
                ptr::null(),
                0,
            ))?;
        }
        Ok(Self(handle))
    }
}
impl Drop for Algorithm {
    fn drop(&mut self) {
        // SAFETY: sole owner of the open provider.
        unsafe {
            BCryptCloseAlgorithmProvider(self.0, 0);
        }
    }
}

pub(super) fn random_key() -> Result<[u8; 16]> {
    let mut key = [0; 16];
    // SAFETY: the system provider fills the entire writable key buffer.
    unsafe {
        check(BCryptGenRandom(
            ptr::null_mut(),
            key.as_mut_ptr(),
            16,
            BCRYPT_USE_SYSTEM_PREFERRED_RNG,
        ))?;
    }
    Ok(key)
}

struct Hash(BCRYPT_HASH_HANDLE);
impl Drop for Hash {
    fn drop(&mut self) {
        // SAFETY: the hash handle is valid and exclusively owned.
        unsafe {
            BCryptDestroyHash(self.0);
        }
    }
}

pub(super) fn upload_checksum(guard: &Guard, data: &Payload) -> Result<[u8; 16]> {
    let alg = Algorithm::open(BCRYPT_MD5_ALGORITHM)?;
    let mut handle = ptr::null_mut();
    // SAFETY: CNG owns the hash state until Hash drops before the provider.
    // This checksum is required for CDN metadata only.
    unsafe {
        check(BCryptCreateHash(
            alg.0,
            &mut handle,
            ptr::null_mut(),
            0,
            ptr::null(),
            0,
            0,
        ))?;
    }
    let hash = Hash(handle);
    data.chunks(guard, BLOCK, |chunk, _| {
        // SAFETY: the slice is valid for the call and bounded by BLOCK.
        unsafe {
            check(BCryptHashData(
                hash.0,
                chunk.as_ptr(),
                chunk.len() as u32,
                0,
            ))
        }
    })?;
    let mut bytes = [0; 16];
    // SAFETY: output is the 16-byte MD5 digest expected by the provider.
    unsafe {
        check(BCryptFinishHash(hash.0, bytes.as_mut_ptr(), 16, 0))?;
    }
    Ok(bytes)
}

// Align all non-final calls to both the AES block and WeCom padding unit.
const BLOCK: usize = 256 * 1024;

pub(super) fn encrypted_len(len: u64) -> u64 {
    (len / 16 + 1) * 16
}

pub(super) fn encrypt(
    guard: &Guard,
    key: &[u8; 16],
    data: &Payload,
    mut write: impl FnMut(&[u8]) -> Result<()>,
) -> Result<()> {
    if data.is_empty() {
        guard.check()?;
        return write(&aes(key, &[], true, None, true)?);
    }
    data.chunks(guard, BLOCK, |chunk, last| {
        let wire = aes(key, chunk, true, None, last)?;
        write(&wire)
    })
}

pub(super) enum DownloadKey {
    WeChat([u8; 16]),
    WeCom([u8; 32]),
}

pub(super) fn decrypt(guard: &Guard, key: DownloadKey, wire: &Payload) -> Result<Payload> {
    use std::io::Write;
    if wire.is_empty() || !wire.len().is_multiple_of(16) {
        return Err(Error::Media);
    }
    let mut file = tempfile::tempfile().map_err(|_| Error::Attachment)?;
    let mut iv = [0; 16];
    if let DownloadKey::WeCom(key) = &key {
        iv.copy_from_slice(&key[..16]);
    }
    wire.chunks(guard, BLOCK, |chunk, last| {
        let bytes = match &key {
            DownloadKey::WeChat(key) => aes(key, chunk, false, None, last)?,
            DownloadKey::WeCom(key) => {
                let mut bytes = aes(key, chunk, false, Some(&mut iv), false)?;
                if last {
                    let n = *bytes.last().ok_or(Error::Media)? as usize;
                    if !(1..=32).contains(&n)
                        || n > bytes.len()
                        || !bytes[bytes.len() - n..].iter().all(|&v| v as usize == n)
                    {
                        return Err(Error::Media);
                    }
                    bytes.truncate(bytes.len() - n);
                }
                bytes
            }
        };
        file.write_all(&bytes).map_err(|_| Error::Attachment)
    })?;
    Payload::new(file)
}

fn aes(
    key: &[u8],
    input: &[u8],
    encrypt: bool,
    iv: Option<&mut [u8; 16]>,
    pad: bool,
) -> Result<Vec<u8>> {
    let (mode, iv, iv_len, flags) = if let Some(iv) = iv {
        (BCRYPT_CHAIN_MODE_CBC, iv.as_mut_ptr(), 16, 0)
    } else {
        (
            BCRYPT_CHAIN_MODE_ECB,
            ptr::null_mut(),
            0,
            if pad { BCRYPT_BLOCK_PADDING } else { 0 },
        )
    };
    let alg = Algorithm::open(BCRYPT_AES_ALGORITHM)?;
    let mut handle = ptr::null_mut();
    let len = u32::try_from(input.len()).map_err(|_| Error::Media)?;
    let cap = len.checked_add(16).ok_or(Error::Media)?;
    let mut output = vec![0; cap as usize];
    let mut written = 0;
    // SAFETY: CNG owns the key object until DestroyKey. CBC uses a live 16-byte IV and
    // the output includes room for one complete PKCS#7 block.
    unsafe {
        check(BCryptSetProperty(
            alg.0,
            BCRYPT_CHAINING_MODE,
            mode.cast(),
            (("ChainingModeECB".len() + 1) * 2) as u32,
            0,
        ))?;
        check(BCryptGenerateSymmetricKey(
            alg.0,
            &mut handle,
            ptr::null_mut(),
            0,
            key.as_ptr(),
            key.len() as u32,
            0,
        ))?;
        let op = if encrypt {
            BCryptEncrypt
        } else {
            BCryptDecrypt
        };
        let result = op(
            handle,
            input.as_ptr(),
            len,
            ptr::null(),
            iv,
            iv_len,
            output.as_mut_ptr(),
            cap,
            &mut written,
            flags,
        );
        BCryptDestroyKey(handle);
        check(result)?;
    }
    output.truncate(written as usize);
    Ok(output)
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn wecom_download_uses_32_byte_padding() {
        let key = [7; 32];
        let mut iv = [7; 16];
        let mut input = b"sample".to_vec();
        input.resize(32, 26);
        let wire = aes(&key, &input, true, Some(&mut iv), false).unwrap();
        assert_eq!(
            decrypt(&Guard::default(), DownloadKey::WeCom(key), &wire.into())
                .unwrap()
                .bytes(),
            b"sample"
        );
        let mut iv = [7; 16];
        let mut input = vec![0x5e; BLOCK + 32];
        input[BLOCK..].fill(32);
        let wire = aes(&key, &input, true, Some(&mut iv), false).unwrap();
        assert_eq!(
            decrypt(&Guard::default(), DownloadKey::WeCom(key), &wire.into())
                .unwrap()
                .bytes(),
            input[..BLOCK]
        );
    }
    #[test]
    fn cdn_padding_and_metadata() {
        assert_eq!(
            upload_checksum(&Guard::default(), &b"abc".to_vec().into()).unwrap(),
            [
                0x90, 0x01, 0x50, 0x98, 0x3c, 0xd2, 0x4f, 0xb0, 0xd6, 0x96, 0x3f, 0x7d, 0x28, 0xe1,
                0x7f, 0x72
            ]
        );
        let key = random_key().unwrap();
        let guard = Guard::default();
        for len in [
            0,
            1,
            15,
            16,
            17,
            2048,
            BLOCK - 1,
            BLOCK,
            BLOCK + 1,
            BLOCK * 2 + 17,
        ] {
            let data = vec![7; len];
            let mut ciphertext = Vec::new();
            encrypt(&guard, &key, &data.clone().into(), |buf| {
                ciphertext.extend_from_slice(buf);
                Ok(())
            })
            .unwrap();
            assert_eq!(ciphertext.len() as u64, encrypted_len(len as u64));
            assert_eq!(ciphertext, aes(&key, &data, true, None, true).unwrap());
            assert_eq!(
                decrypt(&guard, DownloadKey::WeChat(key), &ciphertext.into())
                    .unwrap()
                    .bytes(),
                data
            );
        }
    }
}
