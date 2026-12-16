#ifndef EL_STD_RAND_RT_H
#define EL_STD_RAND_RT_H

#ifndef EL_RT_FN
#define EL_RT_FN static inline
#endif

#include <errno.h>
#include <fcntl.h>
#include <stdbool.h>
#include <stdint.h>
#include <stdio.h>
#include <stdlib.h>
#include <string.h>
#include <unistd.h>

EL_RT_FN uint64_t el_std_rand_rotl(uint64_t x, int k) {
    return (x << k) | (x >> (64 - k));
}

EL_RT_FN uint64_t el_std_rand_splitmix64(uint64_t* state) {
    uint64_t z = (*state += UINT64_C(0x9e3779b97f4a7c15));
    z = (z ^ (z >> 30)) * UINT64_C(0xbf58476d1ce4e5b9);
    z = (z ^ (z >> 27)) * UINT64_C(0x94d049bb133111eb);
    return z ^ (z >> 31);
}

EL_RT_FN uint64_t el_std_rand_xoshiro_next(uint64_t* s0, uint64_t* s1, uint64_t* s2, uint64_t* s3) {
    uint64_t a = *s0;
    uint64_t b = *s1;
    uint64_t c = *s2;
    uint64_t d = *s3;
    uint64_t result = el_std_rand_rotl(b * 5, 7) * 9;
    uint64_t t = b << 17;
    c ^= a;
    d ^= b;
    b ^= c;
    a ^= d;
    c ^= t;
    d = el_std_rand_rotl(d, 45);
    *s0 = a;
    *s1 = b;
    *s2 = c;
    *s3 = d;
    return result;
}

EL_RT_FN int64_t el_std_rand_int_range(
    uint64_t* s0,
    uint64_t* s1,
    uint64_t* s2,
    uint64_t* s3,
    int64_t lo,
    int64_t hi
) {
    uint64_t span = (uint64_t)hi - (uint64_t)lo;
    uint64_t limit = UINT64_MAX - (UINT64_MAX % span);
    uint64_t r;
    do {
        r = el_std_rand_xoshiro_next(s0, s1, s2, s3);
    } while (r >= limit);
    uint64_t off = r % span;
    return (int64_t)((uint64_t)lo + off);
}

EL_RT_FN double el_std_rand_u64_to_f01(uint64_t x) {
    return (double)(x >> 11) * (1.0 / 9007199254740992.0);
}

EL_RT_FN void el_std_rand_free(void* p) {
    free(p);
}

EL_RT_FN bool el_std_rand_os_seed(uint64_t* out_seed, void* out_meta) {
    uint64_t* meta = (uint64_t*)out_meta;
    int fd = open("/dev/urandom", O_RDONLY);
    if (fd < 0) {
        const char* msg = strerror(errno);
        size_t n = strlen(msg);
        char* buf = (char*)malloc(n + 1);
        if (!buf) {
            fprintf(stderr, "elephant panic: out of memory\n");
            exit(1);
        }
        if (n > 0) memcpy(buf, msg, n);
        buf[n] = '\0';
        meta[0] = (uint64_t)(uintptr_t)buf;
        meta[1] = (uint64_t)n;
        return false;
    }
    uint64_t val = 0;
    size_t got = 0;
    unsigned char* p = (unsigned char*)&val;
    while (got < sizeof(val)) {
        ssize_t n = read(fd, p + got, sizeof(val) - got);
        if (n < 0) {
            if (errno == EINTR) continue;
            int err = errno;
            close(fd);
            const char* msg = strerror(err);
            size_t mlen = strlen(msg);
            char* buf = (char*)malloc(mlen + 1);
            if (!buf) {
                fprintf(stderr, "elephant panic: out of memory\n");
                exit(1);
            }
            if (mlen > 0) memcpy(buf, msg, mlen);
            buf[mlen] = '\0';
            meta[0] = (uint64_t)(uintptr_t)buf;
            meta[1] = (uint64_t)mlen;
            return false;
        }
        if (n == 0) break;
        got += (size_t)n;
    }
    close(fd);
    if (got != sizeof(val)) {
        const char* msg = "short read from /dev/urandom";
        size_t mlen = strlen(msg);
        char* buf = (char*)malloc(mlen + 1);
        if (!buf) {
            fprintf(stderr, "elephant panic: out of memory\n");
            exit(1);
        }
        memcpy(buf, msg, mlen + 1);
        meta[0] = (uint64_t)(uintptr_t)buf;
        meta[1] = (uint64_t)mlen;
        return false;
    }
    *out_seed = val;
    return true;
}

#endif
