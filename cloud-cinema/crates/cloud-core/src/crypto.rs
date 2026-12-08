//! Cryptographic primitives for CloudCinema (MIT):
//! 1. `M115Crypto`: 115 Cloud Drive 1024-bit RSA PKCS#1 v1.5 + custom XOR payload cipher
//!    for `proapi.115.com/app/chrome/downurl` & `proapi.115.com/android/2.0/ufile/download`.
//! 2. `CredentialCipher`: AES-256-GCM authenticated encryption for storing cloud credentials
//!    and exportable backup archives.

use crate::error::{CloudError, Result};
use aes_gcm::{
    aead::{Aead, KeyInit},
    Aes256Gcm, Nonce,
};
use base64::{engine::general_purpose::STANDARD as B64, Engine};
use num_bigint::BigUint;
use rand::RngCore;
use sha2::{Digest, Sha256};

/// 115 M115 payload cipher (MIT implementation).
pub struct M115Crypto;

impl M115Crypto {
    const KEY_LENGTH: usize = 128;

    const XOR_KEY_SEED: [u8; 144] = [
        0xf0, 0xe5, 0x69, 0xae, 0xbf, 0xdc, 0xbf, 0x8a, 0x1a, 0x45, 0xe8, 0xbe, 0x7d, 0xa6, 0x73,
        0xb8, 0xde, 0x8f, 0xe7, 0xc4, 0x45, 0xda, 0x86, 0xc4, 0x9b, 0x64, 0x8b, 0x14, 0x6a, 0xb4,
        0xf1, 0xaa, 0x38, 0x01, 0x35, 0x9e, 0x26, 0x69, 0x2c, 0x86, 0x00, 0x6b, 0x4f, 0xa5, 0x36,
        0x34, 0x62, 0xa6, 0x2a, 0x96, 0x68, 0x18, 0xf2, 0x4a, 0xfd, 0xbd, 0x6b, 0x97, 0x8f, 0x4d,
        0x8f, 0x89, 0x13, 0xb7, 0x6c, 0x8e, 0x93, 0xed, 0x0e, 0x0d, 0x48, 0x3e, 0xd7, 0x2f, 0x88,
        0xd8, 0xfe, 0xfe, 0x7e, 0x86, 0x50, 0x95, 0x4f, 0xd1, 0xeb, 0x83, 0x26, 0x34, 0xdb, 0x66,
        0x7b, 0x9c, 0x7e, 0x9d, 0x7a, 0x81, 0x32, 0xea, 0xb6, 0x33, 0xde, 0x3a, 0xa9, 0x59, 0x34,
        0x66, 0x3b, 0xaa, 0xba, 0x81, 0x60, 0x48, 0xb9, 0xd5, 0x81, 0x9c, 0xf8, 0x6c, 0x84, 0x77,
        0xff, 0x54, 0x78, 0x26, 0x5f, 0xbe, 0xe8, 0x1e, 0x36, 0x9f, 0x34, 0x80, 0x5c, 0x45, 0x2c,
        0x9b, 0x76, 0xd5, 0x1b, 0x8f, 0xcc, 0xc3, 0xb8, 0xf5,
    ];

    const XOR_CLIENT_KEY: [u8; 12] = [
        0x78, 0x06, 0xad, 0x4c, 0x33, 0x86, 0x5d, 0x18, 0x4c, 0x01, 0x3f, 0x46,
    ];

    const MOD_HEX: &'static str = concat!(
        "8686980c0f5a24c4b9d43020cd2c22703ff3f450756529058b1cf88f09b86021",
        "36477198a6e2683149659bd122c33592fdb5ad47944ad1ea4d36c6b172aad633",
        "8c3bb6ac6227502d010993ac967d1aef00f0c8e038de2e4d3bc2ec368af2e9f1",
        "0a6f1eda4f7262f136420c07c331b871bf139f74f3010e3c4fe57df3afb71683"
    );

    pub fn generate_key() -> [u8; 16] {
        let mut key = [0u8; 16];
        rand::thread_rng().fill_bytes(&mut key);
        key
    }

    fn rsa_n() -> BigUint {
        BigUint::parse_bytes(Self::MOD_HEX.as_bytes(), 16).expect("valid static RSA modulus")
    }

    fn rsa_e() -> BigUint {
        BigUint::from(0x10001u32)
    }

    fn xor_derive_key(seed: &[u8], size: usize) -> Vec<u8> {
        let mut out = vec![0u8; size];
        for i in 0..size {
            let mut b = seed[i].wrapping_add(Self::XOR_KEY_SEED[size * i]);
            b ^= Self::XOR_KEY_SEED[size * (size - i - 1)];
            out[i] = b;
        }
        out
    }

    fn xor_transform(data: &mut [u8], key: &[u8]) {
        let key_size = key.len();
        let len = data.len();
        let mod4 = len % 4;
        for i in 0..mod4 {
            data[i] ^= key[i % key_size];
        }
        for i in mod4..len {
            data[i] ^= key[(i - mod4) % key_size];
        }
    }

    fn rsa_encrypt_blocks(input: &[u8], n: &BigUint, e: &BigUint) -> Vec<u8> {
        let mut out = Vec::new();
        let mut rng = rand::thread_rng();
        let mut pos = 0;
        while pos < input.len() {
            let slice_size = (Self::KEY_LENGTH - 11).min(input.len() - pos);
            let pad_size = Self::KEY_LENGTH - slice_size - 3;
            let mut pad = vec![0u8; pad_size];
            rng.fill_bytes(&mut pad);

            let mut block = vec![0u8; Self::KEY_LENGTH];
            block[0] = 0;
            block[1] = 2;
            for i in 0..pad_size {
                block[2 + i] = (pad[i] % 0xff).wrapping_add(1);
            }
            block[pad_size + 2] = 0;
            block[pad_size + 3..].copy_from_slice(&input[pos..pos + slice_size]);

            let msg = BigUint::from_bytes_be(&block);
            let enc = msg.modpow(e, n).to_bytes_be();
            if enc.len() < Self::KEY_LENGTH {
                out.resize(out.len() + (Self::KEY_LENGTH - enc.len()), 0);
            }
            out.extend_from_slice(&enc);
            pos += slice_size;
        }
        out
    }

    fn rsa_decrypt_blocks(input: &[u8], n: &BigUint, exp: &BigUint) -> Vec<u8> {
        let mut out = Vec::new();
        let mut pos = 0;
        while pos < input.len() {
            let slice_size = Self::KEY_LENGTH.min(input.len() - pos);
            let msg = BigUint::from_bytes_be(&input[pos..pos + slice_size]);
            let dec = msg.modpow(exp, n).to_bytes_be();
            if let Some(sep) = dec.iter().skip(1).position(|&b| b == 0) {
                out.extend_from_slice(&dec[sep + 2..]);
            }
            pos += slice_size;
        }
        out
    }

    /// Encode request payload JSON bytes into base64 `data` parameter for 115 proapi.
    pub fn encode(input: &[u8], key: &[u8; 16]) -> String {
        let mut buf = Vec::with_capacity(16 + input.len());
        buf.extend_from_slice(key);
        buf.extend_from_slice(input);

        let derived = Self::xor_derive_key(key, 4);
        Self::xor_transform(&mut buf[16..], &derived);
        buf[16..].reverse();
        Self::xor_transform(&mut buf[16..], &Self::XOR_CLIENT_KEY);

        let encrypted = Self::rsa_encrypt_blocks(&buf, &Self::rsa_n(), &Self::rsa_e());
        B64.encode(encrypted)
    }

    /// Decode base64 `data` response returned by 115 proapi using the request's 16-byte `key`.
    pub fn decode(b64_input: &str, key: &[u8; 16]) -> Result<Vec<u8>> {
        let raw = B64
            .decode(b64_input.trim())
            .map_err(|e| CloudError::Crypto(format!("invalid base64 in 115 response: {e}")))?;
        let dec = Self::rsa_decrypt_blocks(&raw, &Self::rsa_n(), &Self::rsa_e());
        if dec.len() <= 16 {
            return Err(CloudError::Crypto(
                "decoded 115 response payload is too short".to_string(),
            ));
        }
        let seed = &dec[..16];
        let mut output = dec[16..].to_vec();
        let seed_key = Self::xor_derive_key(seed, 12);
        Self::xor_transform(&mut output, &seed_key);
        output.reverse();
        let req_key = Self::xor_derive_key(key, 4);
        Self::xor_transform(&mut output, &req_key);
        Ok(output)
    }

    /// Test-only helper demonstrating the exact reverse XOR layer (independent of 115's private RSA key).
    pub fn encode_server_response_layer(plaintext: &[u8], server_seed: &[u8; 16], client_key: &[u8; 16]) -> Vec<u8> {
        let mut buf = plaintext.to_vec();
        let req_key = Self::xor_derive_key(client_key, 4);
        Self::xor_transform(&mut buf, &req_key);
        buf.reverse();
        let seed_key = Self::xor_derive_key(server_seed, 12);
        Self::xor_transform(&mut buf, &seed_key);
        let mut framed = Vec::with_capacity(16 + buf.len());
        framed.extend_from_slice(server_seed);
        framed.extend_from_slice(&buf);
        framed
    }

    pub fn decode_server_response_layer(framed: &[u8], client_key: &[u8; 16]) -> Result<Vec<u8>> {
        if framed.len() <= 16 {
            return Err(CloudError::Crypto("framed payload too short".into()));
        }
        let seed = &framed[..16];
        let mut output = framed[16..].to_vec();
        let seed_key = Self::xor_derive_key(seed, 12);
        Self::xor_transform(&mut output, &seed_key);
        output.reverse();
        let req_key = Self::xor_derive_key(client_key, 4);
        Self::xor_transform(&mut output, &req_key);
        Ok(output)
    }
}

/// AES-256-GCM credential vault for local database & encrypted backup exports.
pub struct CredentialCipher {
    cipher: Aes256Gcm,
}

impl CredentialCipher {
    pub fn from_passphrase(passphrase: &str) -> Self {
        let mut hasher = Sha256::new();
        hasher.update(b"cloud-cinema-vault-v1:");
        hasher.update(passphrase.as_bytes());
        let key_bytes = hasher.finalize();
        let cipher = Aes256Gcm::new_from_slice(&key_bytes).expect("32-byte SHA-256 key");
        Self { cipher }
    }

    pub fn encrypt(&self, plaintext: &str) -> Result<String> {
        let mut nonce_bytes = [0u8; 12];
        rand::thread_rng().fill_bytes(&mut nonce_bytes);
        let nonce = Nonce::from_slice(&nonce_bytes);
        let ciphertext = self
            .cipher
            .encrypt(nonce, plaintext.as_bytes())
            .map_err(|e| CloudError::Crypto(format!("aes-gcm encrypt failed: {e}")))?;

        let mut combined = Vec::with_capacity(12 + ciphertext.len());
        combined.extend_from_slice(&nonce_bytes);
        combined.extend_from_slice(&ciphertext);
        Ok(format!("v1:{}", B64.encode(combined)))
    }

    pub fn decrypt(&self, token: &str) -> Result<String> {
        let payload = token
            .strip_prefix("v1:")
            .ok_or_else(|| CloudError::Crypto("unsupported ciphertext prefix".into()))?;
        let combined = B64
            .decode(payload)
            .map_err(|e| CloudError::Crypto(format!("invalid base64 ciphertext: {e}")))?;
        if combined.len() <= 12 {
            return Err(CloudError::Crypto("ciphertext too short".into()));
        }
        let nonce = Nonce::from_slice(&combined[..12]);
        let plaintext = self
            .cipher
            .decrypt(nonce, &combined[12..])
            .map_err(|e| CloudError::Crypto(format!("aes-gcm decrypt failed: {e}")))?;
        String::from_utf8(plaintext)
            .map_err(|e| CloudError::Crypto(format!("invalid utf8 plaintext: {e}")))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn m115_encode_produces_128_byte_aligned_rsa_ciphertext() {
        let key = [0x11u8; 16];
        let b64 = M115Crypto::encode(br#"{"pickcode":"abc123456"}"#, &key);
        let raw = B64.decode(&b64).expect("valid base64");
        assert_eq!(raw.len() % 128, 0);
        assert!(raw.len() >= 128);
    }

    #[test]
    fn m115_xor_response_layer_roundtrip() {
        let client_key = M115Crypto::generate_key();
        let server_seed = M115Crypto::generate_key();
        let json = br#"{"12345":{"file_name":"Movie.4K.REMUX.mkv","url":{"url":"https://cdn.115.com/test"}}}"#;
        let framed = M115Crypto::encode_server_response_layer(json, &server_seed, &client_key);
        let decoded = M115Crypto::decode_server_response_layer(&framed, &client_key).unwrap();
        assert_eq!(decoded, json);
    }

    #[test]
    fn credential_cipher_roundtrip_and_wrong_key_fails() {
        let vault = CredentialCipher::from_passphrase("my-secret-pass");
        let enc = vault.encrypt("__pus=abc; __puus=xyz").unwrap();
        assert!(enc.starts_with("v1:"));
        assert_eq!(vault.decrypt(&enc).unwrap(), "__pus=abc; __puus=xyz");

        let wrong_vault = CredentialCipher::from_passphrase("wrong-pass");
        assert!(wrong_vault.decrypt(&enc).is_err());
    }
}
