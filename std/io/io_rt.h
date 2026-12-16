#ifndef EL_STD_IO_RT_H
#define EL_STD_IO_RT_H

#ifndef EL_RT_FN
#define EL_RT_FN static inline
#endif

#include <errno.h>
#include <stdbool.h>
#include <stdint.h>
#include <stdio.h>
#include <stdlib.h>
#include <string.h>

EL_RT_FN void el_std_io_write(int64_t is_err, void* ptr, int64_t len, bool newline) {
    FILE* f = is_err ? stderr : stdout;
    if (ptr && len > 0) {
        fwrite(ptr, 1, (size_t)len, f);
    }
    if (newline) {
        fputc('\n', f);
    }
    fflush(f);
}

EL_RT_FN void el_std_io_flush(int64_t is_err) {
    fflush(is_err ? stderr : stdout);
}

EL_RT_FN void el_std_io_free(void* p) {
    free(p);
}

EL_RT_FN char* el_std_io_dup_cstr(const char* s, int64_t* out_len) {
    size_t n = strlen(s);
    char* buf = (char*)malloc(n + 1);
    if (!buf) {
        fprintf(stderr, "elephant panic: out of memory\n");
        exit(1);
    }
    if (n > 0) memcpy(buf, s, n);
    buf[n] = '\0';
    *out_len = (int64_t)n;
    return buf;
}

EL_RT_FN bool el_std_io_read_line(void* out_meta) {
    uint64_t* meta = (uint64_t*)out_meta;
    size_t cap = 64;
    size_t len = 0;
    char* buf = (char*)malloc(cap);
    if (!buf) {
        fprintf(stderr, "elephant panic: out of memory\n");
        exit(1);
    }
    int ch;
    while ((ch = fgetc(stdin)) != EOF) {
        if (ch == '\n') break;
        if (len + 1 >= cap) {
            cap *= 2;
            char* nb = (char*)realloc(buf, cap);
            if (!nb) {
                free(buf);
                fprintf(stderr, "elephant panic: out of memory\n");
                exit(1);
            }
            buf = nb;
        }
        buf[len++] = (char)ch;
    }
    if (ch == EOF && len == 0) {
        free(buf);
        return false;
    }
    if (len > 0 && buf[len - 1] == '\r') len--;
    buf[len] = '\0';
    meta[0] = (uint64_t)(uintptr_t)buf;
    meta[1] = (uint64_t)len;
    return true;
}

EL_RT_FN bool el_std_io_read_all_stdin(void* out_meta) {
    uint64_t* meta = (uint64_t*)out_meta;
    size_t cap = 4096;
    size_t len = 0;
    char* buf = (char*)malloc(cap);
    if (!buf) {
        fprintf(stderr, "elephant panic: out of memory\n");
        exit(1);
    }
    for (;;) {
        if (len + 1 >= cap) {
            cap *= 2;
            char* nb = (char*)realloc(buf, cap);
            if (!nb) {
                free(buf);
                fprintf(stderr, "elephant panic: out of memory\n");
                exit(1);
            }
            buf = nb;
        }
        size_t n = fread(buf + len, 1, cap - 1 - len, stdin);
        len += n;
        if (n == 0) {
            if (ferror(stdin)) {
                int err = errno;
                free(buf);
                int64_t elen = 0;
                char* ebuf = el_std_io_dup_cstr(strerror(err), &elen);
                meta[0] = (uint64_t)(uintptr_t)ebuf;
                meta[1] = (uint64_t)elen;
                return false;
            }
            break;
        }
    }
    buf[len] = '\0';
    meta[0] = (uint64_t)(uintptr_t)buf;
    meta[1] = (uint64_t)len;
    return true;
}

#endif
