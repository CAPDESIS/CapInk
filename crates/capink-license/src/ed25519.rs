//! Pure-Rust, `#![forbid(unsafe_code)]` RFC 8032 Ed25519 implementation (TweetNaCl / Ref10 field arithmetic).

use sha2::{Digest, Sha512};
use subtle::{Choice, ConditionallySelectable, ConstantTimeEq};
use zeroize::Zeroize as _;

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
    let choice = Choice::from(b & 1);
    for i in 0..16 {
        i64::conditional_swap(&mut p[i], &mut q[i], choice);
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

fn fe_unpack(n: &[u8; 32]) -> Option<Fe> {
    let mut o = FE_ZERO;
    for i in 0..16 {
        o[i] = i64::from(n[2 * i]) + (i64::from(n[2 * i + 1]) << 8);
    }
    o[15] &= 0x7fff;

    // Enforce canonical y < p (p = 2^255 - 19 = [0xffed, 0xffff, ..., 0xffff, 0x7fff]).
    let hi_all_ones = o[15] == 0x7fff && o[1..15].iter().all(|&limb| limb == 0xffff);
    if hi_all_ones && o[0] >= 0xffed {
        return None;
    }

    Some(o)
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
    let mut p_copy = [FE_ZERO; 4];
    for i in (0..256).rev() {
        let b = (s[i / 8] >> (i & 7)) & 1;
        pt_cswap(&mut p, &mut q_work, b);
        pt_add(&mut q_work, &p);
        p_copy = p;
        pt_add(&mut p, &p_copy);
        pt_cswap(&mut p, &mut q_work, b);
    }
    let result = p;
    p.zeroize();
    q_work.zeroize();
    p_copy.zeroize();
    result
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
    let y = fe_unpack(p_bytes)?;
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

    // RFC 8032 §5.1.3: reject non-canonical encoding where x == 0 and sign bit == 1.
    if fe_pack(&x) == [0u8; 32] && (p_bytes[31] >> 7) == 1 {
        return None;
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
    let out = mod_l(&mut x);
    x.zeroize();
    out
}

fn clamp_scalar(s: &mut [u8; 32]) {
    s[0] &= 248;
    s[31] &= 127;
    s[31] |= 64;
}

pub fn public_key_from_seed(seed: &[u8; 32]) -> [u8; 32] {
    let mut d: [u8; 64] = Sha512::digest(seed).into();
    let mut a = [0u8; 32];
    a.copy_from_slice(&d[0..32]);
    clamp_scalar(&mut a);
    let pt = pt_scalarbase(&a);
    d.zeroize();
    a.zeroize();
    pt_pack(&pt)
}

pub fn sign(seed: &[u8; 32], message: &[u8]) -> [u8; 64] {
    let mut d: [u8; 64] = Sha512::digest(seed).into();
    let mut a = [0u8; 32];
    a.copy_from_slice(&d[0..32]);
    clamp_scalar(&mut a);

    let pk = pt_pack(&pt_scalarbase(&a));

    let mut hasher = Sha512::new();
    hasher.update(&d[32..64]);
    hasher.update(message);
    let mut r_hash: [u8; 64] = hasher.finalize().into();
    let mut r = reduce(&r_hash);

    let r_pt = pt_scalarbase(&r);
    let r_packed = pt_pack(&r_pt);

    let mut h_k = Sha512::new();
    h_k.update(r_packed);
    h_k.update(pk);
    h_k.update(message);
    let mut k_hash: [u8; 64] = h_k.finalize().into();
    let mut k = reduce(&k_hash);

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

    d.zeroize();
    a.zeroize();
    r_hash.zeroize();
    r.zeroize();
    k_hash.zeroize();
    k.zeroize();
    x.zeroize();

    let mut sig = [0u8; 64];
    sig[0..32].copy_from_slice(&r_packed);
    sig[32..64].copy_from_slice(&s);
    sig
}

fn is_small_order(pt: &Point) -> bool {
    // Reject all 8 small-order torsion points: 8 * A == identity iff A is in E[8].
    // In extended coordinates [X, Y, Z, T], the neutral point (0, 1) satisfies X == 0 && Y == Z.
    let mut doubled = *pt;
    for _ in 0..3 {
        let copy = doubled;
        pt_add(&mut doubled, &copy);
    }
    let is_x_zero = fe_pack(&doubled[0]).ct_eq(&[0u8; 32]);
    let is_y_eq_z = fe_pack(&doubled[1]).ct_eq(&fe_pack(&doubled[2]));
    bool::from(is_x_zero & is_y_eq_z)
}

fn unpack_valid_pubkey(pubkey: &[u8; 32]) -> Option<Point> {
    let p = pt_unpack_neg(pubkey)?;
    if is_small_order(&p) {
        return None;
    }
    Some(p)
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum VerifyError {
    InvalidKey,
    InvalidSignature,
}

#[cfg(test)]
pub(crate) fn is_valid_public_key(pubkey: &[u8; 32]) -> bool {
    unpack_valid_pubkey(pubkey).is_some()
}

pub(crate) fn verify_checked(
    pubkey: &[u8; 32],
    message: &[u8],
    sig: &[u8; 64],
) -> Result<(), VerifyError> {
    let p = unpack_valid_pubkey(pubkey).ok_or(VerifyError::InvalidKey)?;

    // Enforce canonical S < L (anti-malleability per RFC 8032 §5.1.7)
    let mut s = [0u8; 32];
    s.copy_from_slice(&sig[32..64]);
    if !is_canonical_scalar(&s) {
        return Err(VerifyError::InvalidSignature);
    }

    let mut r_bytes = [0u8; 32];
    r_bytes.copy_from_slice(&sig[0..32]);
    let r_pt = pt_unpack_neg(&r_bytes).ok_or(VerifyError::InvalidSignature)?;
    if is_small_order(&r_pt) {
        return Err(VerifyError::InvalidSignature);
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

    if bool::from(check_r.ct_eq(&r_bytes)) {
        Ok(())
    } else {
        Err(VerifyError::InvalidSignature)
    }
}

#[cfg(test)]
pub fn verify(pubkey: &[u8; 32], message: &[u8], sig: &[u8; 64]) -> bool {
    verify_checked(pubkey, message, sig).is_ok()
}

fn is_canonical_scalar(s: &[u8; 32]) -> bool {
    // Constant-time borrow subtraction: s < L iff final borrow == 1.
    let mut borrow: u16 = 0;
    for i in 0..32 {
        let lhs = u16::from(s[i]);
        let rhs = u16::from(L[i]) + borrow;
        let diff = lhs.wrapping_sub(rhs);
        borrow = (diff >> 8) & 1;
    }
    borrow == 1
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

    #[test]
    fn rfc8032_section_7_1_test_vector_3_two_bytes() {
        let seed: [u8; 32] =
            decode_hex("c5aa8df43f9f837bedb7442f31dcb7b166d38535076f094b85ce3a2e0b4458f7")
                .try_into()
                .unwrap();
        let expected_pk: [u8; 32] =
            decode_hex("fc51cd8e6218a1a38da47ed00230f0580816ed13ba3303ac5deb911548908025")
                .try_into()
                .unwrap();
        let expected_sig: [u8; 64] = decode_hex(
            "6291d657deec24024827e69c3abe01a30ce548a284743a445e3680d7db5ac3ac18ff9b538d16f290ae67f760984dc6594a7c15e9716ed28dc027beceea1ec40a",
        )
        .try_into()
        .unwrap();

        let pk = public_key_from_seed(&seed);
        assert_eq!(pk, expected_pk);
        assert!(is_valid_public_key(&pk));
        let sig = sign(&seed, &[0xaf, 0x82]);
        assert_eq!(sig, expected_sig);
        assert!(verify(&pk, &[0xaf, 0x82], &sig));
        assert!(!verify(&pk, &[0xaf, 0x83], &sig));
    }

    #[test]
    fn rejects_malleable_s_equals_l_and_s_above_l() {
        let seed = [11u8; 32];
        let pk = public_key_from_seed(&seed);
        let msg = b"capink-malleability";
        let sig = sign(&seed, msg);
        assert!(verify(&pk, msg, &sig));

        assert!(!is_canonical_scalar(&L));
        let mut l_minus_one = L;
        l_minus_one[0] -= 1;
        assert!(is_canonical_scalar(&l_minus_one));
        let mut l_plus_one = L;
        l_plus_one[0] += 1;
        assert!(!is_canonical_scalar(&l_plus_one));

        let mut sig_l = sig;
        sig_l[32..64].copy_from_slice(&L);
        assert!(!verify(&pk, msg, &sig_l));

        let mut sig_max = sig;
        sig_max[32..64].fill(0xff);
        assert!(!verify(&pk, msg, &sig_max));
    }

    #[test]
    fn rejects_non_canonical_y_ge_p_and_x_zero_sign_one() {
        let seed = [21u8; 32];
        let pk = public_key_from_seed(&seed);
        let msg = b"capink-canonical";
        let sig = sign(&seed, msg);

        // y = p = 2^255 - 19
        let mut y_eq_p = [0xffu8; 32];
        y_eq_p[0] = 0xed;
        y_eq_p[31] = 0x7f;
        assert!(fe_unpack(&y_eq_p).is_none());
        assert!(pt_unpack_neg(&y_eq_p).is_none());
        assert!(!is_valid_public_key(&y_eq_p));
        assert!(!verify(&y_eq_p, msg, &sig));

        // y = 2^255 - 1 (all 0xff)
        let y_max = [0xffu8; 32];
        assert!(fe_unpack(&y_max).is_none());
        assert!(!is_valid_public_key(&y_max));
        assert!(!verify(&y_max, msg, &sig));

        // Signature R with non-canonical y >= p must also be rejected
        let mut sig_bad_r = sig;
        sig_bad_r[0..32].copy_from_slice(&y_eq_p);
        assert!(!verify(&pk, msg, &sig_bad_r));

        // y = p - 1 IS canonical for fe_unpack
        let mut y_p_minus_1 = y_eq_p;
        y_p_minus_1[0] = 0xec;
        assert!(fe_unpack(&y_p_minus_1).is_some());

        // x == 0 with sign bit == 1 for (0, 1) and (0, -1)
        let mut id_neg_sign = [0u8; 32];
        id_neg_sign[0] = 1;
        id_neg_sign[31] = 0x80;
        assert!(pt_unpack_neg(&id_neg_sign).is_none());
        assert!(!is_valid_public_key(&id_neg_sign));
        assert!(!verify(&id_neg_sign, msg, &sig));

        let mut order2_neg_sign = y_p_minus_1;
        order2_neg_sign[31] |= 0x80;
        assert!(pt_unpack_neg(&order2_neg_sign).is_none());
        assert!(!is_valid_public_key(&order2_neg_sign));

        let mut sig_x0_sign1 = sig;
        sig_x0_sign1[0..32].copy_from_slice(&id_neg_sign);
        assert!(!verify(&pk, msg, &sig_x0_sign1));
    }

    #[test]
    fn rejects_small_order_torsion_public_keys() {
        let seed = [5u8; 32];
        let msg = b"torsion-test";
        let sig = sign(&seed, msg);

        // Order 1 (identity): (0, 1)
        let mut identity = [0u8; 32];
        identity[0] = 1;
        assert!(pt_unpack_neg(&identity).is_some());
        assert!(!is_valid_public_key(&identity));
        assert!(!verify(&identity, msg, &sig));

        // Order 2: (0, -1) = (0, p - 1)
        let mut order2 = [0xffu8; 32];
        order2[0] = 0xec;
        order2[31] = 0x7f;
        assert!(pt_unpack_neg(&order2).is_some());
        assert!(!is_valid_public_key(&order2));
        assert!(!verify(&order2, msg, &sig));

        // Order 4: (±sqrt(-1), 0) -> y = 0, sign = 0 or 1
        let order4 = [0u8; 32];
        assert!(pt_unpack_neg(&order4).is_some());
        assert!(!is_valid_public_key(&order4));
        assert!(!verify(&order4, msg, &sig));
    }

    #[test]
    fn rejects_order8_torsion_and_non_curve_points_and_verifies_borrow() {
        let seed = [31u8; 32];
        let msg = b"torsion-order8";
        let sig = sign(&seed, msg);

        // Order-8 torsion point and its sign-flipped variant
        let order8: [u8; 32] =
            decode_hex("c7176a703d4dd84fba3c0b760d10670f2a2053fa2c39ccc64ec7fd7792ac037a")
                .try_into()
                .unwrap();
        let mut order8_flipped = order8;
        order8_flipped[31] |= 0x80;
        for pt in [order8, order8_flipped] {
            assert!(pt_unpack_neg(&pt).is_some());
            assert!(!is_valid_public_key(&pt));
            assert!(!verify(&pt, msg, &sig));
        }

        // Second order-4 point: y = 0, sign bit = 1
        let mut order4_neg = [0u8; 32];
        order4_neg[31] = 0x80;
        assert!(pt_unpack_neg(&order4_neg).is_some());
        assert!(!is_valid_public_key(&order4_neg));
        assert!(!verify(&order4_neg, msg, &sig));

        // Non-curve canonical y ([2, 0, ..])
        let mut non_curve = [0u8; 32];
        non_curve[0] = 2;
        assert!(fe_unpack(&non_curve).is_some());
        assert!(pt_unpack_neg(&non_curve).is_none());
        assert!(!is_valid_public_key(&non_curve));
        assert!(!verify(&non_curve, msg, &sig));

        // Canonical scalar borrow subtraction edge cases
        assert!(is_canonical_scalar(&[0u8; 32]));
        let mut s_below_top_limb = [0xffu8; 32];
        s_below_top_limb[31] = 0x0f;
        assert!(is_canonical_scalar(&s_below_top_limb));

        let mut s_above_mid = [0u8; 32];
        s_above_mid[31] = 0x10;
        s_above_mid[16] = 1;
        assert!(!is_canonical_scalar(&s_above_mid));

        // RFC 8032 §7.1 Vector 4 (TEST 1024) key derivation & 1023-byte message sign/verify
        let v4_seed: [u8; 32] =
            decode_hex("f5e5767cf153319517630f226876b86c8160cc583bc013744c6bf255f5cc0ee5")
                .try_into()
                .unwrap();
        let v4_expected_pk: [u8; 32] =
            decode_hex("278117fc144c72340f67d0f2316e8386ceffbf2b2428c9c51fef7c597f1d426e")
                .try_into()
                .unwrap();
        let v4_pk = public_key_from_seed(&v4_seed);
        assert_eq!(v4_pk, v4_expected_pk);
        assert!(is_valid_public_key(&v4_pk));
        let msg_1023: Vec<u8> = (0..1023usize).map(|i| (i & 0xff) as u8).collect();
        let sig_1023 = sign(&v4_seed, &msg_1023);
        assert!(verify(&v4_pk, &msg_1023, &sig_1023));
        let mut flipped_1023 = msg_1023;
        flipped_1023[1022] ^= 1;
        assert!(!verify(&v4_pk, &flipped_1023, &sig_1023));

        // RFC 8032 §7.1 Vector 5 (TEST SHA(abc)) exact KAT
        let v5_seed: [u8; 32] =
            decode_hex("833fe62409237b9d62ec77587520911e9a759cec1d19755b7da901b96dca3d42")
                .try_into()
                .unwrap();
        let v5_expected_pk: [u8; 32] =
            decode_hex("ec172b93ad5e563bf4932c70e1245034c35467ef2efd4d64ebf819683467e2bf")
                .try_into()
                .unwrap();
        let v5_msg = decode_hex(
            "ddaf35a193617abacc417349ae20413112e6fa4e89a97ea20a9eeee64b55d39a2192992a274fc1a836ba3c23a3feebbd454d4423643ce80e2a9ac94fa54ca49f",
        );
        let v5_expected_sig: [u8; 64] = decode_hex(
            "dc2a4459e7369633a52b1bf277839a00201009a3efbf3ecb69bea2186c26b58909351fc9ac90b3ecfdfbc7c66431e0303dca179c138ac17ad9bef1177331a704",
        )
        .try_into()
        .unwrap();
        let v5_pk = public_key_from_seed(&v5_seed);
        assert_eq!(v5_pk, v5_expected_pk);
        assert_eq!(sign(&v5_seed, &v5_msg), v5_expected_sig);
        assert!(verify(&v5_pk, &v5_msg, &v5_expected_sig));
    }

    #[test]
    fn verify_checked_distinguishes_invalid_key_and_invalid_signature() {
        let seed = [41u8; 32];
        let pk = public_key_from_seed(&seed);
        let msg = b"verify-checked-msg";
        let sig = sign(&seed, msg);

        assert_eq!(verify_checked(&pk, msg, &sig), Ok(()));

        let mut bad_sig = sig;
        bad_sig[0] ^= 0x01;
        assert_eq!(
            verify_checked(&pk, msg, &bad_sig),
            Err(VerifyError::InvalidSignature)
        );
        assert_eq!(
            verify_checked(&pk, b"wrong-msg", &sig),
            Err(VerifyError::InvalidSignature)
        );

        // Torsion key (identity) and non-canonical y >= p return InvalidKey
        let mut identity = [0u8; 32];
        identity[0] = 1;
        assert_eq!(
            verify_checked(&identity, msg, &sig),
            Err(VerifyError::InvalidKey)
        );
        assert_eq!(
            verify_checked(&[0xffu8; 32], msg, &sig),
            Err(VerifyError::InvalidKey)
        );
    }

    #[test]
    fn rejects_small_order_r_in_verify_checked() {
        let seed = [47u8; 32];
        let pk = public_key_from_seed(&seed);
        let msg = b"small-order-r-check";
        let valid_sig = sign(&seed, msg);

        assert!(!is_small_order(&pt_unpack_neg(&pk).unwrap()));

        // Identity point R = (0, 1) with forged s = k * a mod L so s * B - k * A == R holds
        // algebraically; strict verification must still reject R because R is small-order.
        let mut identity = [0u8; 32];
        identity[0] = 1;
        assert!(is_small_order(&pt_unpack_neg(&identity).unwrap()));

        let mut d: [u8; 64] = Sha512::digest(seed).into();
        let mut a = [0u8; 32];
        a.copy_from_slice(&d[0..32]);
        clamp_scalar(&mut a);
        d.zeroize();

        let mut h = Sha512::new();
        h.update(identity);
        h.update(pk);
        h.update(msg);
        let h_digest: [u8; 64] = h.finalize().into();
        let k = reduce(&h_digest);

        let mut x = [0i64; 64];
        for i in 0..32 {
            for j in 0..32 {
                x[i + j] += i64::from(k[i]) * i64::from(a[j]);
            }
        }
        let s = mod_l(&mut x);
        a.zeroize();
        assert!(is_canonical_scalar(&s));

        let neg_pk = unpack_valid_pubkey(&pk).unwrap();
        let mut check_pt = pt_scalarmult(&neg_pk, &k);
        let sb = pt_scalarbase(&s);
        pt_add(&mut check_pt, &sb);
        assert_eq!(pt_pack(&check_pt), identity);

        let mut forged_sig = [0u8; 64];
        forged_sig[0..32].copy_from_slice(&identity);
        forged_sig[32..64].copy_from_slice(&s);
        assert_eq!(
            verify_checked(&pk, msg, &forged_sig),
            Err(VerifyError::InvalidSignature)
        );

        // Other small-order R points (order 2, order 4, order 8) must also be rejected
        let mut order2 = [0xffu8; 32];
        order2[0] = 0xec;
        order2[31] = 0x7f;
        let order4 = [0u8; 32];
        let mut order4_neg = [0u8; 32];
        order4_neg[31] = 0x80;
        let order8: [u8; 32] =
            decode_hex("c7176a703d4dd84fba3c0b760d10670f2a2053fa2c39ccc64ec7fd7792ac037a")
                .try_into()
                .unwrap();

        for small_r in [order2, order4, order4_neg, order8] {
            assert!(is_small_order(&pt_unpack_neg(&small_r).unwrap()));
            let mut sig_bad_r = valid_sig;
            sig_bad_r[0..32].copy_from_slice(&small_r);
            assert_eq!(
                verify_checked(&pk, msg, &sig_bad_r),
                Err(VerifyError::InvalidSignature)
            );
        }
    }
}
