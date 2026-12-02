#ifndef ELEPHANT_RT_H
#define ELEPHANT_RT_H

#ifndef _DEFAULT_SOURCE
#define _DEFAULT_SOURCE
#endif
#ifndef _POSIX_C_SOURCE
#define _POSIX_C_SOURCE 200809L
#endif

#include <stdint.h>
#include <stdbool.h>
#include <stddef.h>
#include <stdlib.h>
#include <stdio.h>
#include <string.h>
#include <errno.h>
#include <unistd.h>
#include <sys/wait.h>
#include <sys/stat.h>
#include <dirent.h>
#include <time.h>
#include <pthread.h>
#include <fcntl.h>

static int el_argc = 0;
static char** el_argv = NULL;

typedef struct {
    uint8_t _unused;
} ElNil;

static inline ElNil el_nil(void) {
    ElNil n = {0};
    return n;
}

static inline void el_panic(const char* msg) {
    fprintf(stderr, "elephant panic: %s\n", msg);
    exit(1);
}

typedef struct {
    char* data;
    size_t len;
    size_t cap;
} ElString;

static inline ElString el_string_from_cstr(const char* s) {
    size_t len = strlen(s);
    size_t cap = len + 1;
    char* buf = (char*)malloc(cap);
    if (!buf) el_panic("out of memory");
    memcpy(buf, s, cap);
    ElString out = { buf, len, cap };
    return out;
}

static inline void el_string_drop(ElString* s) {
    if (s && s->data) {
        free(s->data);
        s->data = NULL;
        s->len = 0;
        s->cap = 0;
    }
}

static inline ElString el_string_clone(const ElString* s) {
    size_t cap = s->len + 1;
    char* buf = (char*)malloc(cap);
    if (!buf) el_panic("out of memory");
    if (s->data && s->len > 0) {
        memcpy(buf, s->data, s->len);
    }
    buf[s->len] = '\0';
    ElString out = { buf, s->len, cap };
    return out;
}

static inline int64_t el_string_len(const ElString* s) {
    return (int64_t)s->len;
}

static inline ElString el_string_concat(const ElString* a, const ElString* b) {
    size_t len = a->len + b->len;
    size_t cap = len + 1;
    char* buf = (char*)malloc(cap);
    if (!buf) el_panic("out of memory");
    if (a->data && a->len > 0) memcpy(buf, a->data, a->len);
    if (b->data && b->len > 0) memcpy(buf + a->len, b->data, b->len);
    buf[len] = '\0';
    ElString out = { buf, len, cap };
    return out;
}

static inline bool el_string_eq(const ElString* a, const ElString* b) {
    if (a->len != b->len) return false;
    if (a->len == 0) return true;
    return memcmp(a->data, b->data, a->len) == 0;
}

static inline ElNil el_string_push(ElString* s, const ElString* suffix) {
    if (suffix->len == 0) return el_nil();
    size_t new_len = s->len + suffix->len;
    if (new_len + 1 > s->cap) {
        size_t new_cap = s->cap == 0 ? 16 : s->cap * 2;
        while (new_cap < new_len + 1) new_cap *= 2;
        char* buf = (char*)realloc(s->data, new_cap);
        if (!buf) el_panic("out of memory");
        s->data = buf;
        s->cap = new_cap;
    }
    memcpy(s->data + s->len, suffix->data, suffix->len);
    s->len = new_len;
    s->data[s->len] = '\0';
    return el_nil();
}

static inline ElNil el_string_push_byte(ElString* s, int64_t b) {
    size_t new_len = s->len + 1;
    if (new_len + 1 > s->cap) {
        size_t new_cap = s->cap == 0 ? 16 : s->cap * 2;
        while (new_cap < new_len + 1) new_cap *= 2;
        char* buf = (char*)realloc(s->data, new_cap);
        if (!buf) el_panic("out of memory");
        s->data = buf;
        s->cap = new_cap;
    }
    s->data[s->len] = (char)(b & 0xFF);
    s->len = new_len;
    s->data[s->len] = '\0';
    return el_nil();
}

static inline ElString el_string_slice(const ElString* s, int64_t start, int64_t end) {
    int64_t slen = (int64_t)s->len;
    if (start < 0) start = 0;
    if (start > slen) start = slen;
    if (end < start) end = start;
    if (end > slen) end = slen;
    size_t len = (size_t)(end - start);
    char* buf = (char*)malloc(len + 1);
    if (!buf) el_panic("out of memory");
    if (s->data && len > 0) {
        memcpy(buf, s->data + start, len);
    }
    buf[len] = '\0';
    ElString out = { buf, len, len + 1 };
    return out;
}

static inline uint64_t el_string_hash(const ElString* s) {
    uint64_t h = 14695981039346656037ULL;
    for (size_t i = 0; i < s->len; i++) {
        h ^= (uint8_t)s->data[i];
        h *= 1099511628211ULL;
    }
    return h;
}

static inline uint64_t el_u64_hash(uint64_t x) {
    uint64_t z = x + 0x9e3779b97f4a7c15ULL;
    z = (z ^ (z >> 30)) * 0xbf58476d1ce4e5b9ULL;
    z = (z ^ (z >> 27)) * 0x94d049bb133111ebULL;
    return z ^ (z >> 31);
}

static inline uint64_t el_int_hash(int64_t x) {
    return el_u64_hash((uint64_t)x);
}

static inline uint64_t el_bool_hash(bool b) {
    return el_u64_hash(b ? 1ULL : 0ULL);
}

static inline uint64_t el_hash_combine(uint64_t seed, uint64_t val) {
    uint64_t x = val + 0x9e3779b97f4a7c15ULL + (seed << 6) + (seed >> 2);
    return seed ^ x;
}

static inline ElNil el_io_println(const ElString* s) {
    printf("%.*s\n", (int)s->len, s->data ? s->data : "");
    return el_nil();
}

static inline ElNil el_io_print(const ElString* s) {
    printf("%.*s", (int)s->len, s->data ? s->data : "");
    return el_nil();
}

static inline ElNil el_io_eprintln(const ElString* s) {
    fprintf(stderr, "%.*s\n", (int)s->len, s->data ? s->data : "");
    return el_nil();
}

static inline ElNil el_io_println_int(int64_t n) {
    printf("%lld\n", (long long)n);
    return el_nil();
}

static inline ElString el_int_to_string(int64_t n) {
    char buf[32];
    int written = snprintf(buf, sizeof(buf), "%lld", (long long)n);
    if (written < 0) el_panic("snprintf failed");
    return el_string_from_cstr(buf);
}

static inline ElString el_u64_to_string(uint64_t n) {
    char buf[32];
    int written = snprintf(buf, sizeof(buf), "%llu", (unsigned long long)n);
    if (written < 0) el_panic("snprintf failed");
    return el_string_from_cstr(buf);
}

static inline uint64_t el_check_shift_s(int64_t s, uint64_t width) {
    if (s < 0 || (uint64_t)s >= width) {
        el_panic("shift count out of range");
    }
    return (uint64_t)s;
}

static inline uint64_t el_check_shift_u(uint64_t s, uint64_t width) {
    if (s >= width) {
        el_panic("shift count out of range");
    }
    return s;
}

static inline ElString el_float_to_string(double f) {
    char buf[64];
    int written = snprintf(buf, sizeof(buf), "%g", f);
    if (written < 0) el_panic("snprintf failed");
    return el_string_from_cstr(buf);
}

static inline ElString el_bool_to_string(bool b) {
    return el_string_from_cstr(b ? "True" : "False");
}

static inline bool el_parse_int_raw(const ElString* s, int64_t* out) {
    if (!s->data || s->len == 0) return false;
    errno = 0;
    char* end = NULL;
    long long v = strtoll(s->data, &end, 10);
    if (errno != 0 || end != s->data + s->len) return false;
    *out = (int64_t)v;
    return true;
}

static inline bool el_parse_float_raw(const ElString* s, double* out) {
    if (!s->data || s->len == 0) return false;
    errno = 0;
    char* end = NULL;
    double v = strtod(s->data, &end);
    if (errno != 0 || end != s->data + s->len) return false;
    *out = v;
    return true;
}

static inline bool el_fs_exists(const ElString* path) {
    const char* p = path->data ? path->data : "";
    return access(p, F_OK) == 0;
}

static inline bool el_fs_read_raw(const ElString* path, ElString* out_content, ElString* out_err) {
    const char* p = path->data ? path->data : "";
    FILE* f = fopen(p, "rb");
    if (!f) {
        *out_err = el_string_from_cstr(strerror(errno));
        return false;
    }
    if (fseek(f, 0, SEEK_END) != 0) {
        *out_err = el_string_from_cstr(strerror(errno));
        fclose(f);
        return false;
    }
    long sz = ftell(f);
    if (sz < 0) {
        *out_err = el_string_from_cstr(strerror(errno));
        fclose(f);
        return false;
    }
    rewind(f);
    size_t len = (size_t)sz;
    char* buf = (char*)malloc(len + 1);
    if (!buf) el_panic("out of memory");
    size_t nread = len > 0 ? fread(buf, 1, len, f) : 0;
    if (nread != len && ferror(f)) {
        *out_err = el_string_from_cstr("read error");
        free(buf);
        fclose(f);
        return false;
    }
    fclose(f);
    buf[nread] = '\0';
    out_content->data = buf;
    out_content->len = nread;
    out_content->cap = len + 1;
    return true;
}

static inline bool el_fs_write_raw(const ElString* path, const ElString* content, ElString* out_err) {
    const char* p = path->data ? path->data : "";
    FILE* f = fopen(p, "wb");
    if (!f) {
        *out_err = el_string_from_cstr(strerror(errno));
        return false;
    }
    if (content->len > 0 && content->data) {
        size_t written = fwrite(content->data, 1, content->len, f);
        if (written != content->len) {
            *out_err = el_string_from_cstr("write error");
            fclose(f);
            return false;
        }
    }
    if (fclose(f) != 0) {
        *out_err = el_string_from_cstr(strerror(errno));
        return false;
    }
    return true;
}

static inline ElNil el_os_exit(int64_t code) {
    exit((int)code);
    return el_nil();
}

static inline bool el_os_exec_raw(
    const ElString* cmd,
    const ElString* argv_items,
    size_t arg_count,
    int64_t* out_code,
    ElString* out_err
) {
    const char* c = cmd->data ? cmd->data : "";
    char** exec_argv = (char**)malloc(sizeof(char*) * (arg_count + 2));
    if (!exec_argv) el_panic("out of memory");
    exec_argv[0] = (char*)c;
    for (size_t i = 0; i < arg_count; i++) {
        exec_argv[i + 1] = argv_items[i].data ? argv_items[i].data : (char*)"";
    }
    exec_argv[arg_count + 1] = NULL;

    pid_t pid = fork();
    if (pid < 0) {
        *out_err = el_string_from_cstr(strerror(errno));
        free(exec_argv);
        return false;
    }
    if (pid == 0) {
        execvp(c, exec_argv);
        _exit(127);
    }
    free(exec_argv);
    int status = 0;
    if (waitpid(pid, &status, 0) < 0) {
        *out_err = el_string_from_cstr(strerror(errno));
        return false;
    }
    if (WIFEXITED(status)) {
        *out_code = (int64_t)WEXITSTATUS(status);
        return true;
    }
    if (WIFSIGNALED(status)) {
        *out_code = (int64_t)(128 + WTERMSIG(status));
        return true;
    }
    *out_err = el_string_from_cstr("process terminated abnormally");
    return false;
}

static inline bool el_fs_is_dir(const ElString* path) {
    const char* p = path->data ? path->data : "";
    struct stat st;
    if (stat(p, &st) != 0) return false;
    return S_ISDIR(st.st_mode);
}

static inline double el_time_now_secs(void) {
    struct timespec ts;
    if (clock_gettime(CLOCK_MONOTONIC, &ts) != 0) return 0.0;
    return (double)ts.tv_sec + (double)ts.tv_nsec * 1e-9;
}

static inline double el_int_to_float(int64_t n) {
    return (double)n;
}

static inline ElString el_float_format(double f, int64_t decimals) {
    int d = decimals < 0 ? 0 : (decimals > 16 ? 16 : (int)decimals);
    char buf[128];
    int written = snprintf(buf, sizeof(buf), "%.*f", d, f);
    if (written < 0) el_panic("snprintf failed");
    return el_string_from_cstr(buf);
}

static inline int64_t el_string_count_byte(const ElString* s, int64_t b) {
    if (!s->data || s->len == 0) return 0;
    unsigned char target = (unsigned char)(b & 0xFF);
    int64_t count = 0;
    for (size_t i = 0; i < s->len; i++) {
        if ((unsigned char)s->data[i] == target) count++;
    }
    return count;
}

static inline int64_t el_string_find_byte(const ElString* s, int64_t b, int64_t from) {
    if (from < 0) from = 0;
    if (!s->data || (size_t)from >= s->len) return -1;
    const void* found = memchr(s->data + from, (int)(b & 0xFF), s->len - (size_t)from);
    if (!found) return -1;
    return (int64_t)((const char*)found - s->data);
}

static inline int64_t el_string_find_sub(const ElString* s, const ElString* needle, int64_t from) {
    if (from < 0) from = 0;
    if (needle->len == 0) return (size_t)from <= s->len ? from : -1;
    if (!s->data || !needle->data || (size_t)from + needle->len > s->len) return -1;
    size_t pos = (size_t)from;
    size_t limit = s->len - needle->len;
    unsigned char first = (unsigned char)needle->data[0];
    while (pos <= limit) {
        const char* hit = (const char*)memchr(s->data + pos, (int)first, limit - pos + 1);
        if (!hit) return -1;
        size_t idx = (size_t)(hit - s->data);
        if (needle->len == 1 || memcmp(hit + 1, needle->data + 1, needle->len - 1) == 0) {
            return (int64_t)idx;
        }
        pos = idx + 1;
    }
    return -1;
}

static inline bool el_string_eq_slice(const ElString* s, int64_t start, int64_t end, const ElString* other) {
    if (start < 0 || end < start || (size_t)end > s->len) return false;
    size_t slen = (size_t)(end - start);
    if (slen != other->len) return false;
    if (slen == 0) return true;
    return memcmp(s->data + start, other->data, slen) == 0;
}

static inline ElString el_string_to_lower(const ElString* s) {
    size_t len = s->len;
    char* buf = (char*)malloc(len + 1);
    if (!buf) el_panic("out of memory");
    for (size_t i = 0; i < len; i++) {
        unsigned char c = (unsigned char)s->data[i];
        if (c >= 'A' && c <= 'Z') c = (unsigned char)(c + ('a' - 'A'));
        buf[i] = (char)c;
    }
    buf[len] = '\0';
    ElString out = { buf, len, len + 1 };
    return out;
}

static inline int64_t el_thread_cpu_count(void) {
    long n = sysconf(_SC_NPROCESSORS_ONLN);
    return n > 0 ? (int64_t)n : 1;
}

static inline ElString el_string_with_capacity(int64_t cap) {
    size_t c = cap > 0 ? (size_t)cap + 1 : 16;
    char* buf = (char*)malloc(c);
    if (!buf) el_panic("out of memory");
    buf[0] = '\0';
    ElString out = { buf, 0, c };
    return out;
}

static inline bool el_string_eq_slices(
    const ElString* a,
    int64_t a_start,
    const ElString* b,
    int64_t b_start,
    int64_t len
) {
    if (len < 0 || a_start < 0 || b_start < 0) return false;
    if ((size_t)a_start + (size_t)len > a->len) return false;
    if ((size_t)b_start + (size_t)len > b->len) return false;
    if (len == 0) return true;
    return memcmp(a->data + a_start, b->data + b_start, (size_t)len) == 0;
}

static inline bool el_fs_is_real_dir(const ElString* path) {
    const char* p = path->data ? path->data : "";
    struct stat st;
    if (lstat(p, &st) != 0) return false;
    return S_ISDIR(st.st_mode);
}

static inline bool el_fs_read_into_raw(const ElString* path, ElString* buf, ElString* out_err) {
    const char* p = path->data ? path->data : "";
    int fd = open(p, O_RDONLY);
    if (fd < 0) {
        *out_err = el_string_from_cstr(strerror(errno));
        return false;
    }
    struct stat st;
    size_t hint = 0;
    if (fstat(fd, &st) == 0 && st.st_size > 0) {
        hint = (size_t)st.st_size;
    }
    size_t needed = hint + 1;
    if (needed < 4096) needed = 4096;
    if (buf->cap < needed || !buf->data) {
        size_t new_cap = hint > 0 ? hint + hint / 8 + 4096 : 4096;
        char* nb = (char*)realloc(buf->data, new_cap);
        if (!nb) el_panic("out of memory");
        buf->data = nb;
        buf->cap = new_cap;
    }
    size_t total = 0;
    while (1) {
        if (total + 1 >= buf->cap) {
            size_t new_cap = buf->cap * 2;
            char* nb = (char*)realloc(buf->data, new_cap);
            if (!nb) el_panic("out of memory");
            buf->data = nb;
            buf->cap = new_cap;
        }
        ssize_t n = read(fd, buf->data + total, buf->cap - 1 - total);
        if (n < 0) {
            if (errno == EINTR) continue;
            *out_err = el_string_from_cstr(strerror(errno));
            close(fd);
            buf->len = 0;
            buf->data[0] = '\0';
            return false;
        }
        if (n == 0) break;
        total += (size_t)n;
    }
    close(fd);
    buf->len = total;
    buf->data[total] = '\0';
    return true;
}

typedef struct {
    pthread_mutex_t mu;
    pthread_cond_t zero;
    int64_t count;
    size_t refcount;
} ElWaitGroupInner;

typedef struct {
    ElWaitGroupInner* inner;
} ElWaitGroup;

static inline ElWaitGroup el_wg_new(void) {
    ElWaitGroupInner* inner = (ElWaitGroupInner*)malloc(sizeof(ElWaitGroupInner));
    if (!inner) el_panic("out of memory");
    pthread_mutex_init(&inner->mu, NULL);
    pthread_cond_init(&inner->zero, NULL);
    inner->count = 0;
    inner->refcount = 1;
    ElWaitGroup w = { inner };
    return w;
}

static inline void el_wg_drop(ElWaitGroup* p) {
    if (!p || !p->inner) return;
    ElWaitGroupInner* inner = p->inner;
    p->inner = NULL;
    pthread_mutex_lock(&inner->mu);
    inner->refcount--;
    size_t rc = inner->refcount;
    pthread_mutex_unlock(&inner->mu);
    if (rc == 0) {
        pthread_cond_destroy(&inner->zero);
        pthread_mutex_destroy(&inner->mu);
        free(inner);
    }
}

static inline ElWaitGroup el_wg_clone(const ElWaitGroup* p) {
    ElWaitGroupInner* inner = p->inner;
    if (inner) {
        pthread_mutex_lock(&inner->mu);
        inner->refcount++;
        pthread_mutex_unlock(&inner->mu);
    }
    ElWaitGroup w = { inner };
    return w;
}

static inline ElNil el_wg_add(const ElWaitGroup* w, int64_t delta) {
    ElWaitGroupInner* inner = w->inner;
    pthread_mutex_lock(&inner->mu);
    inner->count += delta;
    if (inner->count < 0) {
        pthread_mutex_unlock(&inner->mu);
        el_panic("wg counter became negative");
    }
    if (inner->count == 0) {
        pthread_cond_broadcast(&inner->zero);
    }
    pthread_mutex_unlock(&inner->mu);
    return el_nil();
}

static inline ElNil el_wg_done(const ElWaitGroup* w) {
    return el_wg_add(w, -1);
}

static inline ElNil el_wg_wait(const ElWaitGroup* w) {
    ElWaitGroupInner* inner = w->inner;
    pthread_mutex_lock(&inner->mu);
    while (inner->count > 0) {
        pthread_cond_wait(&inner->zero, &inner->mu);
    }
    pthread_mutex_unlock(&inner->mu);
    return el_nil();
}

static inline bool el_dirent_is_dir(const char* dir_path, size_t dir_len, const struct dirent* ent) {
#ifdef DT_DIR
    if (ent->d_type == DT_DIR) return true;
    if (ent->d_type != DT_UNKNOWN) return false;
#endif
    size_t nlen = strlen(ent->d_name);
    bool need_slash = dir_len > 0 && dir_path[dir_len - 1] != '/';
    size_t total = dir_len + (need_slash ? 1 : 0) + nlen + 1;
    char* full = (char*)malloc(total);
    if (!full) el_panic("out of memory");
    if (dir_len > 0) memcpy(full, dir_path, dir_len);
    size_t pos = dir_len;
    if (need_slash) full[pos++] = '/';
    memcpy(full + pos, ent->d_name, nlen + 1);
    struct stat st;
    bool is_d = lstat(full, &st) == 0 && S_ISDIR(st.st_mode);
    free(full);
    return is_d;
}

static inline void el_string_push_cstr(ElString* s, const char* cstr) {
    size_t clen = strlen(cstr);
    if (clen == 0) return;
    size_t new_len = s->len + clen;
    if (new_len + 1 > s->cap) {
        size_t new_cap = s->cap == 0 ? 16 : s->cap * 2;
        while (new_cap < new_len + 1) new_cap *= 2;
        char* buf = (char*)realloc(s->data, new_cap);
        if (!buf) el_panic("out of memory");
        s->data = buf;
        s->cap = new_cap;
    }
    memcpy(s->data + s->len, cstr, clen);
    s->len = new_len;
    s->data[s->len] = '\0';
}

static inline void el_debug_append_int(ElString* out, int64_t n) {
    char buf[32];
    int written = snprintf(buf, sizeof(buf), "%lld", (long long)n);
    if (written < 0) el_panic("snprintf failed");
    el_string_push_cstr(out, buf);
}

static inline void el_debug_append_u64(ElString* out, uint64_t n) {
    char buf[32];
    int written = snprintf(buf, sizeof(buf), "%llu", (unsigned long long)n);
    if (written < 0) el_panic("snprintf failed");
    el_string_push_cstr(out, buf);
}

static inline void el_debug_append_float(ElString* out, double f) {
    char buf[64];
    int written = snprintf(buf, sizeof(buf), "%g", f);
    if (written < 0) el_panic("snprintf failed");
    el_string_push_cstr(out, buf);
}

static inline void el_debug_append_f32(ElString* out, float f) {
    el_debug_append_float(out, (double)f);
}

static inline void el_debug_append_bool(ElString* out, bool b) {
    el_string_push_cstr(out, b ? "True" : "False");
}

static inline void el_debug_append_nil(ElString* out) {
    el_string_push_cstr(out, "Nil");
}

static inline void el_debug_append_string(ElString* out, const ElString* s) {
    el_string_push_byte(out, '"');
    if (s && s->data) {
        for (size_t i = 0; i < s->len; i++) {
            unsigned char ch = (unsigned char)s->data[i];
            switch (ch) {
                case '"': el_string_push_cstr(out, "\\\""); break;
                case '\\': el_string_push_cstr(out, "\\\\"); break;
                case '\n': el_string_push_cstr(out, "\\n"); break;
                case '\t': el_string_push_cstr(out, "\\t"); break;
                case '\r': el_string_push_cstr(out, "\\r"); break;
                default: el_string_push_byte(out, (int64_t)ch); break;
            }
        }
    }
    el_string_push_byte(out, '"');
}

static inline ElString el_debug_int(const int64_t* p) {
    return el_int_to_string(*p);
}

static inline ElString el_debug_u64(const uint64_t* p) {
    return el_u64_to_string(*p);
}

static inline ElString el_debug_float(const double* p) {
    return el_float_to_string(*p);
}

static inline ElString el_debug_f32(const float* p) {
    return el_float_to_string((double)(*p));
}

static inline ElString el_debug_bool(const bool* p) {
    return el_bool_to_string(*p);
}

static inline ElString el_debug_nil(const ElNil* p) {
    (void)p;
    return el_string_from_cstr("Nil");
}

static inline ElString el_debug_string(const ElString* s) {
    ElString out = { NULL, 0, 0 };
    el_debug_append_string(&out, s);
    return out;
}

static inline ElString el_debug_wg(const ElWaitGroup* p) {
    (void)p;
    return el_string_from_cstr("<WaitGroup>");
}

static inline ElNil el_echo_finish(ElString s) {
    el_io_println(&s);
    el_string_drop(&s);
    return el_nil();
}

static inline int64_t el_string_byte_at_checked(const ElString* s, int64_t idx) {
    if (idx < 0 || (size_t)idx >= s->len) el_panic("string index out of bounds");
    return (int64_t)(unsigned char)s->data[idx];
}

typedef struct {
    const char* data;
    int64_t len;
} ElStrView;

static inline ElStrView el_str_as_view(const ElString* s) {
    ElStrView v = { s->len > 0 ? s->data : NULL, (int64_t)s->len };
    return v;
}

static inline ElStrView el_str_view(const ElString* s, int64_t start, int64_t end) {
    if (start < 0 || end < start || (size_t)end > s->len) {
        el_panic("str.view slice out of bounds");
    }
    int64_t n = end - start;
    ElStrView v = { (s->data && n > 0) ? (s->data + start) : NULL, n };
    return v;
}

static inline ElStrView el_str_view_slice(ElStrView v, int64_t start, int64_t end) {
    if (start < 0 || end < start || end > v.len) {
        el_panic("view.slice out of bounds");
    }
    int64_t n = end - start;
    ElStrView out = { (v.data && n > 0) ? (v.data + start) : NULL, n };
    return out;
}

static inline int64_t el_str_view_len(ElStrView v) {
    return v.len;
}

static inline bool el_str_view_is_empty(ElStrView v) {
    return v.len == 0;
}

static inline int64_t el_str_view_byte_at_checked(ElStrView v, int64_t idx) {
    if (idx < 0 || idx >= v.len) el_panic("str view index out of bounds");
    return (int64_t)(unsigned char)v.data[idx];
}

static inline bool el_str_view_eq(ElStrView a, ElStrView b) {
    if (a.len != b.len) return false;
    if (a.len == 0) return true;
    return memcmp(a.data, b.data, (size_t)a.len) == 0;
}

static inline bool el_str_view_eq_str(ElStrView a, const ElString* b) {
    if ((size_t)a.len != b->len) return false;
    if (a.len == 0) return true;
    return memcmp(a.data, b->data, (size_t)a.len) == 0;
}

static inline bool el_str_view_starts_with(ElStrView v, const ElString* p) {
    if ((size_t)v.len < p->len) return false;
    if (p->len == 0) return true;
    return memcmp(v.data, p->data, p->len) == 0;
}

static inline int64_t el_str_view_find_byte_raw(ElStrView v, int64_t start, int64_t byte) {
    if (start < 0 || !v.data || start >= v.len) return -1;
    const void* found = memchr(v.data + start, (int)(byte & 0xFF), (size_t)(v.len - start));
    if (!found) return -1;
    return (int64_t)((const char*)found - v.data);
}

static inline ElString el_str_view_to_string(ElStrView v) {
    size_t len = (size_t)v.len;
    char* buf = (char*)malloc(len + 1);
    if (!buf) el_panic("out of memory");
    if (v.data && len > 0) memcpy(buf, v.data, len);
    buf[len] = '\0';
    ElString out = { buf, len, len + 1 };
    return out;
}

static inline void el_str_view_debug_into(ElString* out, const ElStrView* v) {
    el_string_push_byte(out, '"');
    if (v && v->data) {
        for (int64_t i = 0; i < v->len; i++) {
            unsigned char ch = (unsigned char)v->data[i];
            switch (ch) {
                case '"': el_string_push_cstr(out, "\\\""); break;
                case '\\': el_string_push_cstr(out, "\\\\"); break;
                case '\n': el_string_push_cstr(out, "\\n"); break;
                case '\t': el_string_push_cstr(out, "\\t"); break;
                case '\r': el_string_push_cstr(out, "\\r"); break;
                default: el_string_push_byte(out, (int64_t)ch); break;
            }
        }
    }
    el_string_push_byte(out, '"');
}

static inline ElString el_str_view_debug(const ElStrView* v) {
    ElString out = { NULL, 0, 0 };
    el_str_view_debug_into(&out, v);
    return out;
}

#endif
