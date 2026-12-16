#ifndef EL_STD_HASH_RT_H
#define EL_STD_HASH_RT_H

#ifndef EL_RT_FN
#define EL_RT_FN static inline
#endif

#include <stdint.h>
#include <stddef.h>

EL_RT_FN uint64_t el_std_hash_fnv1a_64(void* ptr, int64_t len) {
    uint64_t h = UINT64_C(0xcbf29ce484222325);
    const unsigned char* data = (const unsigned char*)ptr;
    if (data && len > 0) {
        for (int64_t i = 0; i < len; i++) {
            h ^= (uint64_t)data[i];
            h *= UINT64_C(0x100000001b3);
        }
    }
    return h;
}

EL_RT_FN uint32_t el_std_hash_crc32(void* ptr, int64_t len) {
    uint32_t crc = UINT32_C(0xffffffff);
    const unsigned char* data = (const unsigned char*)ptr;
    if (data && len > 0) {
        for (int64_t i = 0; i < len; i++) {
            crc ^= (uint32_t)data[i];
            for (int bit = 0; bit < 8; bit++) {
                uint32_t mask = (uint32_t)-(int32_t)(crc & 1U);
                crc = (crc >> 1) ^ (UINT32_C(0xedb88320) & mask);
            }
        }
    }
    return ~crc;
}

EL_RT_FN uint32_t el_std_hash_rotr32(uint32_t x, int n) {
    return (x >> n) | (x << (32 - n));
}

EL_RT_FN void el_std_hash_sha256_block(uint32_t state[8], const uint8_t block[64]) {
    static const uint32_t k[64] = {
        0x428a2f98U, 0x71374491U, 0xb5c0fbcfU, 0xe9b5dba5U,
        0x3956c25bU, 0x59f111f1U, 0x923f82a4U, 0xab1c5ed5U,
        0xd807aa98U, 0x12835b01U, 0x243185beU, 0x550c7dc3U,
        0x72be5d74U, 0x80deb1feU, 0x9bdc06a7U, 0xc19bf174U,
        0xe49b69c1U, 0xefbe4786U, 0x0fc19dc6U, 0x240ca1ccU,
        0x2de92c6fU, 0x4a7484aaU, 0x5cb0a9dcU, 0x76f988daU,
        0x983e5152U, 0xa831c66dU, 0xb00327c8U, 0xbf597fc7U,
        0xc6e00bf3U, 0xd5a79147U, 0x06ca6351U, 0x14292967U,
        0x27b70a85U, 0x2e1b2138U, 0x4d2c6dfcU, 0x53380d13U,
        0x650a7354U, 0x766a0abbU, 0x81c2c92eU, 0x92722c85U,
        0xa2bfe8a1U, 0xa81a664bU, 0xc24b8b70U, 0xc76c51a3U,
        0xd192e819U, 0xd6990624U, 0xf40e3585U, 0x106aa070U,
        0x19a4c116U, 0x1e376c08U, 0x2748774cU, 0x34b0bcb5U,
        0x391c0cb3U, 0x4ed8aa4aU, 0x5b9cca4fU, 0x682e6ff3U,
        0x748f82eeU, 0x78a5636fU, 0x84c87814U, 0x8cc70208U,
        0x90befffaU, 0xa4506cebU, 0xbef9a3f7U, 0xc67178f2U
    };
    uint32_t w[64];
    for (int i = 0; i < 16; i++) {
        w[i] = ((uint32_t)block[i * 4] << 24)
            | ((uint32_t)block[i * 4 + 1] << 16)
            | ((uint32_t)block[i * 4 + 2] << 8)
            | ((uint32_t)block[i * 4 + 3]);
    }
    for (int i = 16; i < 64; i++) {
        uint32_t s0 = el_std_hash_rotr32(w[i - 15], 7)
            ^ el_std_hash_rotr32(w[i - 15], 18)
            ^ (w[i - 15] >> 3);
        uint32_t s1 = el_std_hash_rotr32(w[i - 2], 17)
            ^ el_std_hash_rotr32(w[i - 2], 19)
            ^ (w[i - 2] >> 10);
        w[i] = w[i - 16] + s0 + w[i - 7] + s1;
    }
    uint32_t a = state[0], b = state[1], c = state[2], d = state[3];
    uint32_t e = state[4], f = state[5], g = state[6], h = state[7];
    for (int i = 0; i < 64; i++) {
        uint32_t s1 = el_std_hash_rotr32(e, 6) ^ el_std_hash_rotr32(e, 11) ^ el_std_hash_rotr32(e, 25);
        uint32_t ch = (e & f) ^ ((~e) & g);
        uint32_t temp1 = h + s1 + ch + k[i] + w[i];
        uint32_t s0 = el_std_hash_rotr32(a, 2) ^ el_std_hash_rotr32(a, 13) ^ el_std_hash_rotr32(a, 22);
        uint32_t maj = (a & b) ^ (a & c) ^ (b & c);
        uint32_t temp2 = s0 + maj;
        h = g;
        g = f;
        f = e;
        e = d + temp1;
        d = c;
        c = b;
        b = a;
        a = temp1 + temp2;
    }
    state[0] += a;
    state[1] += b;
    state[2] += c;
    state[3] += d;
    state[4] += e;
    state[5] += f;
    state[6] += g;
    state[7] += h;
}

EL_RT_FN void el_std_hash_sha256(void* ptr, int64_t len, void* out32) {
    uint32_t state[8] = {
        0x6a09e667U, 0xbb67ae85U, 0x3c6ef372U, 0xa54ff53aU,
        0x510e527fU, 0x9b05688cU, 0x1f83d9abU, 0x5be0cd19U
    };
    const uint8_t* data = (const uint8_t*)ptr;
    uint64_t total = (data && len > 0) ? (uint64_t)len : 0;
    uint64_t offset = 0;
    while (offset + 64 <= total) {
        el_std_hash_sha256_block(state, data + offset);
        offset += 64;
    }
    uint8_t tail[64];
    for (int i = 0; i < 64; i++) tail[i] = 0;
    uint64_t rem = total - offset;
    for (uint64_t i = 0; i < rem; i++) {
        tail[i] = data[offset + i];
    }
    tail[rem] = 0x80;
    if (rem >= 56) {
        el_std_hash_sha256_block(state, tail);
        for (int i = 0; i < 64; i++) tail[i] = 0;
    }
    uint64_t bit_len = total * UINT64_C(8);
    for (int i = 0; i < 8; i++) {
        tail[56 + i] = (uint8_t)((bit_len >> ((7 - i) * 8)) & 0xffU);
    }
    el_std_hash_sha256_block(state, tail);
    uint8_t* out = (uint8_t*)out32;
    for (int i = 0; i < 8; i++) {
        out[i * 4] = (uint8_t)((state[i] >> 24) & 0xffU);
        out[i * 4 + 1] = (uint8_t)((state[i] >> 16) & 0xffU);
        out[i * 4 + 2] = (uint8_t)((state[i] >> 8) & 0xffU);
        out[i * 4 + 3] = (uint8_t)(state[i] & 0xffU);
    }
}

#endif
