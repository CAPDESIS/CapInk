//! Pure-Rust, `#![forbid(unsafe_code)]` RFC 8032 Ed25519 implementation (TweetNaCl / Ref10 field arithmetic).

use sha2::{Digest, Sha512};
use subtle::ConstantTimeEq;

type Fe = [i64; 16];

const FE_ZERO: Fe = [0; 16];
const FE_ONE: Fe = [1, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0];

/// `d = -121665 / 121666 mod p`
const D: Fe = [
    0x78a3, 0x1359, 0x4dca, 0x75eb, 0xd8ab, 0x4141, 0x0a4d, 0x0070, 0xe898, 0x7779, 0x4079, 0x8cc7,
    0xfe73, 0x2b6f, 0x6cee, 0x5203,
];

/// `2 * d mod p`
const D2: Fe = [
    0xf159, 0x26b2, 0x9b94, 0xebd6, 0xb156, 0x8283, 0x149a, 0x00e0, 0xd130, 0xeef3, 0x80f2, 0x198e,
    0xfce7, 0x56df, 0xd9dc, 0x2406,
];

/// Base point X coordinate
const GX: Fe = [
    0xd51a, 0x8f25, 0x2d60, 0xc956, 0xa7b2, 0x9525, 0xc760, 0x692c, 0xdc5c, 0xfdd6, 0xe231, 0xc0a4,
    0x53fe, 0xcd6e, 0x36d3, 0x2169,
];

/// Base point Y coordinate
const GY: Fe = [
    0x6658, 0x6666, 0x6666, 0x6666, 0x6666, 0x6666, 0x6666, 0x6666, 0x6666, 0x6666, 0x6666, 0x6666,
    0x6666, 0x6666, 0x6666, 0x6666,
];

/// `sqrt(-1) mod p`
const I_CONST: Fe = [
    0xa0b0, 0x4a0e, 0x1b27, 0xc4ee, 0xe478, 0xad2f, 0x1806, 0x2f43, 0xd7a7, 0x3dfb, 0x0099, 0x2b4d,
    0xdf0b, 0x4fc1, 0x2480, 0x2b83,
];

/// Group order L
const L: [u8; 32] = [
    0xed, 0xd3, 0xf5, 0x5c, 0x1a, 0x63, 0x12, 0x58, 0xd6, 0x9c, 0xf7, 0xa2, 0xde, 0xf9, 0xde, 0x14,
    0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x10,
];

fn fe_add(a: &Fe, b: &Fe) -> Fe {
    let mut o = FE_ZERO;
    for i in 0..16 {
        o[i] = a[i] + b[i];
    }
    o
}

fn fe_sub(a: &Fe, b: &Fe) -> Fe {
    let mut o = FE_ZERO;
    for i in 0..16 {
        o[i] = a[i] - b[i];
    }
    o
}

fn car25519(o: &mut Fe) {
    for i in 0..16 {
        o[i] += 1 << 16;
        let c = o[i] >> 16;
        if i < 15 {
            o[i + 1] += c - 1;
        } else {
            o[0] += 38 * (c - 1);
        }
        o[i] -= c << 16;
    }
}

fn fe_mul(a: &Fe, b: &Fe) -> Fe {
    let mut t = [0i64; 31];
    for i in 0..16 {
        for j in 0..16 {
            t[i + j] += a[i] * b[j];
        }
    }
    for i in 0..15 {
        t[i] += 38 * t[i + 16];
    }
    let mut o = FE_ZERO;
    o.copy_from_slice(&t[0..16]);
    car25519(&mut o);
    car25519(&mut o);
    o
}

fn fe_sq(a: &Fe) -> Fe {
    fe_mul(a, a)
}

fn fe_cswap(p: &mut Fe, q: &mut Fe, b: u8) {
    let c = !(i64::from(b) - 1);
    for i in 0..16 {
        let t = c & (p[i] ^ q[i]);
        p[i] ^= t;
        q[i] ^= t;
    }
}

fn fe_pack(n: &Fe) -> [u8; 32] {
    let mut t = *n;
    car25519(&mut t);
    car25519(&mut t);
    car25519(&mut t);
    let mut m = FE_ZERO;
    for _ in 0..2 {
        m[0] = t[0] - 0xffed;
        for i in 1..15 {
            m[i] = t[i] - 0xffff - ((m[i - 1] >> 16) & 1);
            m[i - 1] &= 0xffff;
        }
        m[15] = t[15] - 0x7fff - ((m[14] >> 16) & 1);
        let b = ((m[15] >> 16) & 1) as u8;
        m[14] &= 0xffff;
        fe_cswap(&mut t, &mut m, 1 - b);
    }
    let mut o = [0u8; 32];
    for i in 0..16 {
        o[2 * i] = (t[i] & 0xff) as u8;
        o[2 * i + 1] = ((t[i] >> 8) & 0xff) as u8;
    }
    o
}

fn fe_unpack(n: &[u8; 32]) -> Fe {
    let mut o = FE_ZERO;
    for i in 0..16 {
        o[i] = i64::from(n[2 * i]) + (i64::from(n[2 * i + 1]) << 8);
    }
    o[15] &= 0x7fff;
    o
}

fn fe_inv(i: &Fe) -> Fe {
    let mut c = *i;
    for a in (0..=253).rev() {
        c = fe_sq(&c);
        if a != 2 && a != 4 {
            c = fe_mul(&c, i);
        }
    }
    c
}

fn pow2523(i: &Fe) -> Fe {
    let mut c = *i;
    for a in (0..=250).rev() {
        c = fe_sq(&c);
        if a != 1 {
            c = fe_mul(&c, i);
        }
    }
    c
}

fn par25519(a: &Fe) -> u8 {
    fe_pack(a)[0] & 1
}

type Point = [Fe; 4];

fn pt_cswap(p: &mut Point, q: &mut Point, b: u8) {
    for i in 0..4 {
        fe_cswap(&mut p[i], &mut q[i], b);
    }
}

fn pt_add(p: &mut Point, q: &Point) {
    let a = fe_mul(&fe_sub(&p[1], &p[0]), &fe_sub(&q[1], &q[0]));
    let b = fe_mul(&fe_add(&p[1], &p[0]), &fe_add(&q[1], &q[0]));
    let c = fe_mul(&fe_mul(&p[3], &q[3]), &D2);
    let mut d = fe_mul(&p[2], &q[2]);
    d = fe_add(&d, &d);
    let e = fe_sub(&b, &a);
    let f = fe_sub(&d, &c);
    let g = fe_add(&d, &c);
    let h = fe_add(&b, &a);

    p[0] = fe_mul(&e, &f);
    p[1] = fe_mul(&h, &g);
    p[2] = fe_mul(&g, &f);
    p[3] = fe_mul(&e, &h);
}

fn pt_scalarmult(q: &Point, s: &[u8; 32]) -> Point {
    let mut p = [FE_ZERO, FE_ONE, FE_ONE, FE_ZERO];
    let mut q_work = *q;
    for i in (0..256).rev() {
        let b = (s[i / 8] >> (i & 7)) & 1;
        pt_cswap(&mut p, &mut q_work, b);
        pt_add(&mut q_work, &p);
        let p_copy = p;
        pt_add(&mut p, &p_copy);
        pt_cswap(&mut p, &mut q_work, b);
    }
    p
}

fn pt_scalarbase(s: &[u8; 32]) -> Point {
    let q = [GX, GY, FE_ONE, fe_mul(&GX, &GY)];
    pt_scalarmult(&q, s)
}

fn pt_pack(p: &Point) -> [u8; 32] {
    let zi = fe_inv(&p[2]);
    let tx = fe_mul(&p[0], &zi);
    let ty = fe_mul(&p[1], &zi);
    let mut r = fe_pack(&ty);
    r[31] ^= par25519(&tx) << 7;
    r
}

fn pt_unpack_neg(p_bytes: &[u8; 32]) -> Option<Point> {
    let y = fe_unpack(p_bytes);
    let z = FE_ONE;
    let mut u = fe_sq(&y);
    let mut v = fe_mul(&u, &D);
    u = fe_sub(&u, &z);
    v = fe_add(&v, &z);

    let v3 = fe_mul(&fe_sq(&v), &v);
    let v7 = fe_mul(&fe_sq(&v3), &v);
    let mut x = fe_mul(&pow2523(&fe_mul(&u, &v7)), &fe_mul(&u, &v3));

    let vxx = fe_mul(&fe_sq(&x), &v);
    let check_sub = fe_sub(&vxx, &u);
    let check_add = fe_add(&vxx, &u);

    if fe_pack(&check_sub) != [0u8; 32] {
        if fe_pack(&check_add) != [0u8; 32] {
            return None;
        }
        x = fe_mul(&x, &I_CONST);
    }

    if par25519(&x) == (p_bytes[31] >> 7) {
        x = fe_sub(&FE_ZERO, &x);
    }

    let t = fe_mul(&x, &y);
    Some([x, y, z, t])
}

fn mod_l(x: &mut [i64; 64]) -> [u8; 32] {
    for i in (32..=63).rev() {
        let mut carry = 0i64;
        for j in (i - 32)..(i - 12) {
            x[j] += carry - 16 * x[i] * i64::from(L[j - (i - 32)]);
            carry = (x[j] + 128) >> 8;
            x[j] -= carry << 8;
        }
        x[i - 12] += carry;
        x[i] = 0;
    }

    let mut carry = 0i64;
    for j in 0..32 {
        x[j] += carry - (x[31] >> 4) * i64::from(L[j]);
        carry = x[j] >> 8;
        x[j] &= 255;
    }
    for j in 0..32 {
        x[j] -= carry * i64::from(L[j]);
    }
    let mut r = [0u8; 32];
    for i in 0..32 {
        x[i + 1] += x[i] >> 8;
        r[i] = (x[i] & 255) as u8;
    }
    r
}

fn reduce(r: &[u8; 64]) -> [u8; 32] {
    let mut x = [0i64; 64];
    for i in 0..64 {
        x[i] = i64::from(r[i]);
    }
    mod_l(&mut x)
}

fn clamp_scalar(s: &mut [u8; 32]) {
    s[0] &= 248;
    s[31] &= 127;
    s[31] |= 64;
}

pub fn public_key_from_seed(seed: &[u8; 32]) -> [u8; 32] {
    let d = Sha512::digest(seed);
    let mut a = [0u8; 32];
    a.copy_from_slice(&d[0..32]);
    clamp_scalar(&mut a);
    let pt = pt_scalarbase(&a);
    pt_pack(&pt)
}

pub fn sign(seed: &[u8; 32], message: &[u8]) -> [u8; 64] {
    let d = Sha512::digest(seed);
    let mut a = [0u8; 32];
    a.copy_from_slice(&d[0..32]);
    clamp_scalar(&mut a);

    let pk = pt_pack(&pt_scalarbase(&a));

    let mut hasher = Sha512::new();
    hasher.update(&d[32..64]);
    hasher.update(message);
    let r_hash: [u8; 64] = hasher.finalize().into();
    let r = reduce(&r_hash);

    let r_pt = pt_scalarbase(&r);
    let r_packed = pt_pack(&r_pt);

    let mut h_k = Sha512::new();
    h_k.update(r_packed);
    h_k.update(pk);
    h_k.update(message);
    let k_hash: [u8; 64] = h_k.finalize().into();
    let k = reduce(&k_hash);

    let mut x = [0i64; 64];
    for i in 0..32 {
        x[i] = i64::from(r[i]);
    }
    for i in 0..32 {
        for j in 0..32 {
            x[i + j] += i64::from(k[i]) * i64::from(a[j]);
        }
    }
    let s = mod_l(&mut x);

    let mut sig = [0u8; 64];
    sig[0..32].copy_from_slice(&r_packed);
    sig[32..64].copy_from_slice(&s);
    sig
}

pub fn verify(pubkey: &[u8; 32], message: &[u8], sig: &[u8; 64]) -> bool {
    let p = match pt_unpack_neg(pubkey) {
        Some(p) => p,
        None => return false,
    };

    // Enforce canonical S < L (anti-malleability per RFC 8032 §5.1.7)
    let mut s = [0u8; 32];
    s.copy_from_slice(&sig[32..64]);
    if !is_canonical_scalar(&s) {
        return false;
    }

    let mut r_bytes = [0u8; 32];
    r_bytes.copy_from_slice(&sig[0..32]);
    if pt_unpack_neg(&r_bytes).is_none() {
        return false;
    }

    let mut h = Sha512::new();
    h.update(r_bytes);
    h.update(pubkey);
    h.update(message);
    let h_digest: [u8; 64] = h.finalize().into();
    let k = reduce(&h_digest);

    let mut q = pt_scalarmult(&p, &k);
    let sb = pt_scalarbase(&s);
    pt_add(&mut q, &sb);
    let check_r = pt_pack(&q);

    bool::from(check_r.ct_eq(&r_bytes))
}

fn is_canonical_scalar(s: &[u8; 32]) -> bool {
    for i in (0..32).rev() {
        if s[i] < L[i] {
            return true;
        }
        if s[i] > L[i] {
            return false;
        }
    }
    false
}

#[cfg(test)]
mod tests {
    use super::*;

    fn decode_hex(hex: &str) -> Vec<u8> {
        let mut out = Vec::with_capacity(hex.len() / 2);
        let bytes = hex.as_bytes();
        for i in (0..bytes.len()).step_by(2) {
            let hi = (bytes[i] as char).to_digit(16).unwrap() as u8;
            let lo = (bytes[i + 1] as char).to_digit(16).unwrap() as u8;
            out.push((hi << 4) | lo);
        }
        out
    }

    #[test]
    fn rfc8032_section_7_1_test_vector_1_empty() {
        let seed: [u8; 32] =
            decode_hex("9d61b19deffd5a60ba844af492ec2cc44449c5697b326919703bac031cae7f60")
                .try_into()
                .unwrap();
        let expected_pk: [u8; 32] =
            decode_hex("d75a980182b10ab7d54bfed3c964073a0ee172f3daa62325af021a68f707511a")
                .try_into()
                .unwrap();
        let expected_sig: [u8; 64] = decode_hex(
            "e5564300c360ac729086e2cc806e828a84877f1eb8e5d974d873e065224901555fb8821590a33bacc61e39701cf9b46bd25bf5f0595bbe24655141438e7a100b",
        )
        .try_into()
        .unwrap();

        let pk = public_key_from_seed(&seed);
        assert_eq!(pk, expected_pk);
        let sig = sign(&seed, b"");
        assert_eq!(sig, expected_sig);
        assert!(verify(&pk, b"", &sig));

        let mut bad_sig = sig;
        bad_sig[0] ^= 1;
        assert!(!verify(&pk, b"", &bad_sig));
    }

    #[test]
    fn rfc8032_section_7_1_test_vector_2_one_byte() {
        let seed: [u8; 32] =
            decode_hex("4ccd089b28ff96da9db6c346ec114e0f5b8a319f35aba624da8cf6ed4fb8a6fb")
                .try_into()
                .unwrap();
        let expected_pk: [u8; 32] =
            decode_hex("3d4017c3e843895a92b70aa74d1b7ebc9c982ccf2ec4968cc0cd55f12af4660c")
                .try_into()
                .unwrap();
        let expected_sig: [u8; 64] = decode_hex(
            "92a009a9f0d4cab8720e820b5f642540a2b27b5416503f8fb3762223ebdb69da085ac1e43e15996e458f3613d0f11d8c387b2eaeb4302aeeb00d291612bb0c00",
        )
        .try_into()
        .unwrap();

        let pk = public_key_from_seed(&seed);
        assert_eq!(pk, expected_pk);
        let sig = sign(&seed, &[0x72]);
        assert_eq!(sig, expected_sig);
        assert!(verify(&pk, &[0x72], &sig));
        assert!(!verify(&pk, &[0x73], &sig));
    }
}
