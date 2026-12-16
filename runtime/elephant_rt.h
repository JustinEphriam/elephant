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
#include <poll.h>
#include <limits.h>
#include <math.h>

#ifdef EL_SHARD_HEADER
extern int el_argc;
extern char** el_argv;
#else
static int el_argc = 0;
static char** el_argv = NULL;
#endif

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

typedef struct {
    const char* data;
    int64_t len;
} ElStrView;

typedef void* ElRawPtr;
typedef const char* ElCStr;

static inline ElStrView el_str_as_view(const ElString* s) {
    ElStrView v = { s->len > 0 ? s->data : NULL, (int64_t)s->len };
    return v;
}

static inline ElString el_string_from_cstr(const char* s) {
    size_t len = strlen(s);
    size_t cap = len + 1;
    char* buf = (char*)malloc(cap);
    if (!buf) el_panic("out of memory");
    memcpy(buf, s, cap);
    ElString out = { buf, len, cap };
    return out;
}

static inline ElString el_string_from_bytes(const char* s, size_t len) {
    size_t cap = len + 1;
    char* buf = (char*)malloc(cap);
    if (!buf) el_panic("out of memory");
    if (len > 0 && s) memcpy(buf, s, len);
    buf[len] = '\0';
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

static inline bool el_string_eq(const ElString* a, const ElString* b) {
    if (a->len != b->len) return false;
    if (a->len == 0) return true;
    return memcmp(a->data, b->data, a->len) == 0;
}

static inline ElNil el_string_push(ElString* s, ElStrView suffix) {
    if (suffix.len <= 0) return el_nil();
    size_t slen = (size_t)suffix.len;
    size_t new_len = s->len + slen;
    if (new_len + 1 > s->cap) {
        size_t new_cap = s->cap == 0 ? 16 : s->cap * 2;
        while (new_cap < new_len + 1) new_cap *= 2;
        char* buf = (char*)realloc(s->data, new_cap);
        if (!buf) el_panic("out of memory");
        s->data = buf;
        s->cap = new_cap;
    }
    if (suffix.data) memcpy(s->data + s->len, suffix.data, slen);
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

static inline ElNil el_io_println(ElStrView s) {
    printf("%.*s\n", (int)s.len, s.data ? s.data : "");
    return el_nil();
}

static inline ElNil el_io_print(ElStrView s) {
    printf("%.*s", (int)s.len, s.data ? s.data : "");
    return el_nil();
}

static inline ElNil el_io_eprintln(ElStrView s) {
    fprintf(stderr, "%.*s\n", (int)s.len, s.data ? s.data : "");
    return el_nil();
}

static inline void el_assert_fail(const char* file, int64_t line, ElStrView msg) {
    if (msg.data && msg.len > 0) {
        fprintf(stderr, "assertion failed at %s:%lld: %.*s\n", file, (long long)line, (int)msg.len, msg.data);
    } else {
        fprintf(stderr, "assertion failed at %s:%lld\n", file, (long long)line);
    }
    fflush(stderr);
    _exit(1);
}

static inline void el_assert_eq_fail(
    const char* file,
    int64_t line,
    bool expect_eq,
    ElStrView left,
    ElStrView right
) {
    fprintf(
        stderr,
        "assertion failed at %s:%lld: %s\n  left:  %.*s\n  right: %.*s\n",
        file,
        (long long)line,
        expect_eq ? "left != right" : "left == right",
        (int)left.len,
        left.data ? left.data : "",
        (int)right.len,
        right.data ? right.data : ""
    );
    fflush(stderr);
    _exit(1);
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

static inline bool el_parse_int_raw(ElStrView v, int64_t* out) {
    if (!v.data || v.len <= 0) return false;
    if (memchr(v.data, '\0', (size_t)v.len) != NULL) return false;
    char stack_buf[128];
    char* buf = stack_buf;
    if ((size_t)v.len >= sizeof(stack_buf)) {
        buf = (char*)malloc((size_t)v.len + 1);
        if (!buf) el_panic("out of memory");
    }
    memcpy(buf, v.data, (size_t)v.len);
    buf[v.len] = '\0';
    errno = 0;
    char* end = NULL;
    long long val = strtoll(buf, &end, 10);
    bool ok = errno == 0 && end == buf + v.len;
    if (ok) *out = (int64_t)val;
    if (buf != stack_buf) free(buf);
    return ok;
}

static inline bool el_parse_float_raw(ElStrView v, double* out) {
    if (!v.data || v.len <= 0) return false;
    if (memchr(v.data, '\0', (size_t)v.len) != NULL) return false;
    char stack_buf[128];
    char* buf = stack_buf;
    if ((size_t)v.len >= sizeof(stack_buf)) {
        buf = (char*)malloc((size_t)v.len + 1);
        if (!buf) el_panic("out of memory");
    }
    memcpy(buf, v.data, (size_t)v.len);
    buf[v.len] = '\0';
    errno = 0;
    char* end = NULL;
    double val = strtod(buf, &end);
    bool ok = errno == 0 && end == buf + v.len;
    if (ok) *out = val;
    if (buf != stack_buf) free(buf);
    return ok;
}

static inline char* el_str_view_to_cpath(ElStrView v, char* stack_buf, size_t stack_cap) {
    if (v.len < 0) return NULL;
    if (v.len == 0) {
        if (stack_cap == 0) return NULL;
        stack_buf[0] = '\0';
        return stack_buf;
    }
    size_t len = (size_t)v.len;
    if (!v.data || memchr(v.data, '\0', len) != NULL) return NULL;
    char* buf = len < stack_cap ? stack_buf : (char*)malloc(len + 1);
    if (!buf) el_panic("out of memory");
    memcpy(buf, v.data, len);
    buf[len] = '\0';
    return buf;
}

static inline bool el_fs_exists(ElStrView path) {
    char stack_buf[512];
    char* p = el_str_view_to_cpath(path, stack_buf, sizeof(stack_buf));
    if (!p) return false;
    bool ok = access(p, F_OK) == 0;
    if (p != stack_buf) free(p);
    return ok;
}

static inline bool el_fs_read_raw(ElStrView path, ElString* out_content, ElString* out_err) {
    char stack_buf[512];
    char* p = el_str_view_to_cpath(path, stack_buf, sizeof(stack_buf));
    if (!p) {
        *out_err = el_string_from_cstr("path contains null byte");
        return false;
    }
    FILE* f = fopen(p, "rb");
    if (p != stack_buf) free(p);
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

static inline bool el_fs_write_raw(ElStrView path, ElStrView content, ElString* out_err) {
    char stack_buf[512];
    char* p = el_str_view_to_cpath(path, stack_buf, sizeof(stack_buf));
    if (!p) {
        *out_err = el_string_from_cstr("path contains null byte");
        return false;
    }
    FILE* f = fopen(p, "wb");
    if (p != stack_buf) free(p);
    if (!f) {
        *out_err = el_string_from_cstr(strerror(errno));
        return false;
    }
    if (content.len > 0 && content.data) {
        size_t written = fwrite(content.data, 1, (size_t)content.len, f);
        if (written != (size_t)content.len) {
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
    ElStrView cmd,
    const ElString* argv_items,
    size_t arg_count,
    int64_t* out_code,
    ElString* out_err
) {
    char stack_buf[512];
    char* c = el_str_view_to_cpath(cmd, stack_buf, sizeof(stack_buf));
    if (!c) {
        *out_err = el_string_from_cstr("path contains null byte");
        return false;
    }
    char** exec_argv = (char**)malloc(sizeof(char*) * (arg_count + 2));
    if (!exec_argv) el_panic("out of memory");
    exec_argv[0] = c;
    for (size_t i = 0; i < arg_count; i++) {
        exec_argv[i + 1] = argv_items[i].data ? argv_items[i].data : (char*)"";
    }
    exec_argv[arg_count + 1] = NULL;

    pid_t pid = fork();
    if (pid < 0) {
        *out_err = el_string_from_cstr(strerror(errno));
        free(exec_argv);
        if (c != stack_buf) free(c);
        return false;
    }
    if (pid == 0) {
        execvp(c, exec_argv);
        _exit(127);
    }
    free(exec_argv);
    if (c != stack_buf) free(c);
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

static inline bool el_fs_is_dir(ElStrView path) {
    char stack_buf[512];
    char* p = el_str_view_to_cpath(path, stack_buf, sizeof(stack_buf));
    if (!p) return false;
    struct stat st;
    bool ok = stat(p, &st) == 0 && S_ISDIR(st.st_mode);
    if (p != stack_buf) free(p);
    return ok;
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

static inline ElNil el_string_clear(ElString* s) {
    s->len = 0;
    if (s->data) s->data[0] = '\0';
    return el_nil();
}

static inline ElNil el_string_reserve(ElString* s, int64_t additional) {
    if (additional <= 0) return el_nil();
    size_t add = (size_t)additional;
    if (add > SIZE_MAX - s->len - 1) el_panic("out of memory");
    size_t needed = s->len + add + 1;
    if (needed > s->cap) {
        size_t new_cap = s->cap == 0 ? 16 : s->cap * 2;
        while (new_cap < needed) {
            if (new_cap > SIZE_MAX / 2) {
                new_cap = needed;
                break;
            }
            new_cap *= 2;
        }
        bool had_data = s->data != NULL;
        char* buf = (char*)realloc(s->data, new_cap);
        if (!buf) el_panic("out of memory");
        if (!had_data) buf[0] = '\0';
        s->data = buf;
        s->cap = new_cap;
    }
    return el_nil();
}

static inline int64_t el_string_capacity(const ElString* s) {
    return s->cap > 0 ? (int64_t)(s->cap - 1) : 0;
}

static inline bool el_fs_is_real_dir(ElStrView path) {
    char stack_buf[512];
    char* p = el_str_view_to_cpath(path, stack_buf, sizeof(stack_buf));
    if (!p) return false;
    struct stat st;
    bool ok = lstat(p, &st) == 0 && S_ISDIR(st.st_mode);
    if (p != stack_buf) free(p);
    return ok;
}

static inline bool el_fs_read_into_raw(ElStrView path, ElString* buf, ElString* out_err) {
    char stack_buf[512];
    char* p = el_str_view_to_cpath(path, stack_buf, sizeof(stack_buf));
    if (!p) {
        *out_err = el_string_from_cstr("path contains null byte");
        return false;
    }
    int fd = open(p, O_RDONLY);
    if (p != stack_buf) free(p);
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

static inline uint64_t el_ptr_hash(const void* p) {
    return el_u64_hash((uint64_t)(uintptr_t)p);
}

static inline void el_debug_append_ptr(ElString* out, const char* label, const void* p) {
    char buf[96];
    if (p == NULL) {
        snprintf(buf, sizeof(buf), "<%s:null>", label);
    } else {
        snprintf(buf, sizeof(buf), "<%s:%p>", label, p);
    }
    el_string_push_cstr(out, buf);
}

static inline ElString el_debug_ptr(const char* label, const void* p) {
    ElString out = { NULL, 0, 0 };
    el_debug_append_ptr(&out, label, p);
    return out;
}

static inline ElCStr el_str_as_cstr(const ElString* s) {
    return (s && s->data) ? (ElCStr)s->data : "";
}

static inline int64_t el_cstr_len(ElCStr s) {
    if (!s) el_panic("ffi.cstr_len called on null CStr");
    return (int64_t)strlen(s);
}

static inline ElString el_cstr_to_string(ElCStr s) {
    if (!s) el_panic("ffi.cstr_to_string called on null CStr");
    return el_string_from_cstr(s);
}

static inline ElString el_bytes_to_string(ElRawPtr p, int64_t len) {
    if (len < 0) el_panic("ffi.bytes_to_string negative length");
    if (len == 0) return el_string_from_bytes("", 0);
    if (!p) el_panic("ffi.bytes_to_string called on null pointer");
    return el_string_from_bytes((const char*)p, (size_t)len);
}

static inline ElRawPtr el_ptr_add(ElRawPtr p, int64_t offset) {
    if (!p && offset != 0) el_panic("ffi.ptr_add called on null pointer");
    if (!p) return NULL;
    return (ElRawPtr)((uint8_t*)p + offset);
}

static inline ElNil el_echo_finish(ElString s) {
    el_io_println(el_str_as_view(&s));
    el_string_drop(&s);
    return el_nil();
}

static inline int64_t el_string_byte_at_checked(const ElString* s, int64_t idx) {
    if (idx < 0 || (size_t)idx >= s->len) el_panic("string index out of bounds");
    return (int64_t)(unsigned char)s->data[idx];
}

static inline ElString el_str_view_concat(ElStrView a, ElStrView b) {
    size_t alen = a.len > 0 ? (size_t)a.len : 0;
    size_t blen = b.len > 0 ? (size_t)b.len : 0;
    size_t len = alen + blen;
    size_t cap = len + 1;
    char* buf = (char*)malloc(cap);
    if (!buf) el_panic("out of memory");
    if (a.data && alen > 0) memcpy(buf, a.data, alen);
    if (b.data && blen > 0) memcpy(buf + alen, b.data, blen);
    buf[len] = '\0';
    ElString out = { buf, len, cap };
    return out;
}

static inline ElStrView el_str_view_slice(ElStrView v, int64_t start, int64_t end) {
    if (start < 0 || end < start || end > v.len) {
        el_panic("str.view out of bounds");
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

static inline int64_t el_str_view_cmp(ElStrView a, ElStrView b) {
    int64_t n = a.len < b.len ? a.len : b.len;
    if (n > 0) {
        int c = memcmp(a.data, b.data, (size_t)n);
        if (c != 0) return c < 0 ? -1 : 1;
    }
    if (a.len == b.len) return 0;
    return a.len < b.len ? -1 : 1;
}

static inline bool el_is_space_byte(char c) {
    return c == ' ' || c == '\t' || c == '\n' || c == '\r' || c == '\v' || c == '\f';
}

static inline ElStrView el_str_view_trim(ElStrView v) {
    int64_t start = 0;
    int64_t end = v.len;
    while (start < end && el_is_space_byte(v.data[start])) start++;
    while (end > start && el_is_space_byte(v.data[end - 1])) end--;
    ElStrView out = { end > start ? v.data + start : NULL, end - start };
    return out;
}

static inline bool el_str_view_starts_with(ElStrView v, ElStrView p) {
    if (v.len < p.len) return false;
    if (p.len == 0) return true;
    return memcmp(v.data, p.data, (size_t)p.len) == 0;
}

static inline bool el_str_view_ends_with(ElStrView v, ElStrView suffix) {
    if (v.len < suffix.len) return false;
    if (suffix.len == 0) return true;
    return memcmp(v.data + (v.len - suffix.len), suffix.data, (size_t)suffix.len) == 0;
}

static inline int64_t el_str_view_count_byte(ElStrView v, int64_t b) {
    if (!v.data || v.len <= 0) return 0;
    unsigned char target = (unsigned char)(b & 0xFF);
    int64_t count = 0;
    for (int64_t i = 0; i < v.len; i++) {
        if ((unsigned char)v.data[i] == target) count++;
    }
    return count;
}

static inline int64_t el_str_view_find_byte_raw(ElStrView v, int64_t byte, int64_t from) {
    if (from < 0 || !v.data || from >= v.len) return -1;
    const void* found = memchr(v.data + from, (int)(byte & 0xFF), (size_t)(v.len - from));
    if (!found) return -1;
    return (int64_t)((const char*)found - v.data);
}

static inline int64_t el_str_view_find_sub_raw(ElStrView v, ElStrView needle, int64_t from) {
    if (from < 0) return -1;
    if (needle.len == 0) return from <= v.len ? from : -1;
    if (!v.data || !needle.data || from > v.len - needle.len) return -1;
    size_t pos = (size_t)from;
    size_t limit = (size_t)(v.len - needle.len);
    unsigned char first = (unsigned char)needle.data[0];
    while (pos <= limit) {
        const char* hit = (const char*)memchr(v.data + pos, (int)first, limit - pos + 1);
        if (!hit) return -1;
        size_t idx = (size_t)(hit - v.data);
        if (needle.len == 1 || memcmp(hit + 1, needle.data + 1, (size_t)(needle.len - 1)) == 0) {
            return (int64_t)idx;
        }
        pos = idx + 1;
    }
    return -1;
}

static inline int64_t el_str_view_rfind_byte_raw(ElStrView v, int64_t byte) {
    if (!v.data || v.len <= 0) return -1;
    unsigned char target = (unsigned char)(byte & 0xFF);
    for (int64_t i = v.len - 1; i >= 0; i--) {
        if ((unsigned char)v.data[i] == target) return i;
    }
    return -1;
}

static inline int64_t el_str_view_rfind_sub_raw(ElStrView v, ElStrView needle) {
    if (needle.len == 0) return v.len;
    if (!v.data || !needle.data || needle.len > v.len) return -1;
    unsigned char first = (unsigned char)needle.data[0];
    for (int64_t i = v.len - needle.len; i >= 0; i--) {
        if ((unsigned char)v.data[i] == first
            && (needle.len == 1 || memcmp(v.data + i + 1, needle.data + 1, (size_t)(needle.len - 1)) == 0)) {
            return i;
        }
    }
    return -1;
}

static inline ElString el_str_view_to_lower(ElStrView v) {
    size_t len = v.len > 0 ? (size_t)v.len : 0;
    char* buf = (char*)malloc(len + 1);
    if (!buf) el_panic("out of memory");
    for (size_t i = 0; i < len; i++) {
        unsigned char c = (unsigned char)v.data[i];
        if (c >= 'A' && c <= 'Z') c = (unsigned char)(c + ('a' - 'A'));
        buf[i] = (char)c;
    }
    buf[len] = '\0';
    ElString out = { buf, len, len + 1 };
    return out;
}

static inline ElString el_str_view_to_string(ElStrView v) {
    size_t len = v.len > 0 ? (size_t)v.len : 0;
    char* buf = (char*)malloc(len + 1);
    if (!buf) el_panic("out of memory");
    if (v.data && len > 0) memcpy(buf, v.data, len);
    buf[len] = '\0';
    ElString out = { buf, len, len + 1 };
    return out;
}

static inline ElString el_str_view_to_upper(ElStrView v) {
    size_t len = v.len > 0 ? (size_t)v.len : 0;
    char* buf = (char*)malloc(len + 1);
    if (!buf) el_panic("out of memory");
    for (size_t i = 0; i < len; i++) {
        unsigned char c = (unsigned char)v.data[i];
        if (c >= 'a' && c <= 'z') c = (unsigned char)(c - ('a' - 'A'));
        buf[i] = (char)c;
    }
    buf[len] = '\0';
    ElString out = { buf, len, len + 1 };
    return out;
}

static inline bool el_str_view_contains(ElStrView s, ElStrView needle) {
    return el_str_view_find_sub_raw(s, needle, 0) >= 0;
}

static inline ElString el_str_view_replace(ElStrView s, ElStrView from, ElStrView to) {
    if (from.len <= 0 || s.len < from.len) {
        return el_str_view_to_string(s);
    }
    ElString out = { NULL, 0, 0 };
    int64_t pos = 0;
    while (pos <= s.len) {
        int64_t hit = el_str_view_find_sub_raw(s, from, pos);
        if (hit < 0) {
            ElStrView tail = { s.data && pos < s.len ? s.data + pos : NULL, s.len - pos };
            el_string_push(&out, tail);
            break;
        }
        ElStrView pre = { s.data && hit > pos ? s.data + pos : NULL, hit - pos };
        el_string_push(&out, pre);
        el_string_push(&out, to);
        pos = hit + from.len;
    }
    if (!out.data) {
        char* empty = (char*)malloc(1);
        if (!empty) el_panic("out of memory");
        empty[0] = '\0';
        out.data = empty;
        out.cap = 1;
    }
    return out;
}

static inline ElStrView el_str_view_trim_start(ElStrView v) {
    int64_t start = 0;
    while (start < v.len && el_is_space_byte(v.data[start])) start++;
    ElStrView out = { start < v.len ? v.data + start : NULL, v.len - start };
    return out;
}

static inline ElStrView el_str_view_trim_end(ElStrView v) {
    int64_t end = v.len;
    while (end > 0 && el_is_space_byte(v.data[end - 1])) end--;
    ElStrView out = { end > 0 ? v.data : NULL, end };
    return out;
}

static inline ElStrView el_str_view_strip_prefix(ElStrView v, ElStrView prefix) {
    if (!el_str_view_starts_with(v, prefix)) return v;
    int64_t rem = v.len - prefix.len;
    ElStrView out = { rem > 0 ? v.data + prefix.len : NULL, rem };
    return out;
}

static inline ElStrView el_str_view_strip_suffix(ElStrView v, ElStrView suffix) {
    if (!el_str_view_ends_with(v, suffix)) return v;
    int64_t rem = v.len - suffix.len;
    ElStrView out = { rem > 0 ? v.data : NULL, rem };
    return out;
}

static inline ElString el_str_view_repeat(ElStrView v, int64_t count) {
    if (count < 0) el_panic("str.repeat count cannot be negative");
    if (count == 0 || v.len <= 0) return el_string_from_cstr("");
    size_t ulen = (size_t)v.len;
    size_t ucount = (size_t)count;
    if (ucount > (SIZE_MAX - 1) / ulen) el_panic("str.repeat size overflow");
    size_t total = ulen * ucount;
    char* buf = (char*)malloc(total + 1);
    if (!buf) el_panic("out of memory");
    for (size_t i = 0; i < ucount; i++) {
        memcpy(buf + i * ulen, v.data, ulen);
    }
    buf[total] = '\0';
    ElString out = { buf, total, total + 1 };
    return out;
}

static inline ElString el_str_join_raw(const ElString* items, size_t count, ElStrView sep) {
    if (count == 0) return el_string_from_cstr("");
    size_t slen = sep.len > 0 ? (size_t)sep.len : 0;
    size_t total = 0;
    for (size_t i = 0; i < count; i++) {
        if (items[i].len > SIZE_MAX - 1 - total) el_panic("str.join size overflow");
        total += items[i].len;
        if (i > 0) {
            if (slen > SIZE_MAX - 1 - total) el_panic("str.join size overflow");
            total += slen;
        }
    }
    char* buf = (char*)malloc(total + 1);
    if (!buf) el_panic("out of memory");
    size_t pos = 0;
    for (size_t i = 0; i < count; i++) {
        if (i > 0 && slen > 0 && sep.data) {
            memcpy(buf + pos, sep.data, slen);
            pos += slen;
        }
        if (items[i].len > 0 && items[i].data) {
            memcpy(buf + pos, items[i].data, items[i].len);
            pos += items[i].len;
        }
    }
    buf[pos] = '\0';
    ElString out = { buf, pos, total + 1 };
    return out;
}

static inline ElNil el_str_push_int(ElString* s, int64_t n) {
    el_debug_append_int(s, n);
    return el_nil();
}

static inline ElNil el_str_push_u64(ElString* s, uint64_t n) {
    el_debug_append_u64(s, n);
    return el_nil();
}

static inline ElNil el_str_push_float(ElString* s, double f) {
    el_debug_append_float(s, f);
    return el_nil();
}

static inline ElNil el_str_push_repeat(ElString* s, int64_t b, int64_t count) {
    if (count < 0) el_panic("str.push_repeat count cannot be negative");
    if (count == 0) return el_nil();
    size_t ucount = (size_t)count;
    if (ucount > SIZE_MAX - 1 - s->len) el_panic("str.push_repeat size overflow");
    size_t new_len = s->len + ucount;
    if (new_len + 1 > s->cap) {
        size_t new_cap = s->cap == 0 ? 16 : s->cap * 2;
        while (new_cap < new_len + 1) {
            if (new_cap > SIZE_MAX / 2) {
                new_cap = new_len + 1;
                break;
            }
            new_cap *= 2;
        }
        char* buf = (char*)realloc(s->data, new_cap);
        if (!buf) el_panic("out of memory");
        s->data = buf;
        s->cap = new_cap;
    }
    memset(s->data + s->len, (unsigned char)(b & 0xFF), ucount);
    s->len = new_len;
    s->data[s->len] = '\0';
    return el_nil();
}

static inline bool el_char_is_alpha(int64_t c) {
    return (c >= 'a' && c <= 'z') || (c >= 'A' && c <= 'Z');
}

static inline bool el_char_is_digit(int64_t c) {
    return c >= '0' && c <= '9';
}

static inline bool el_char_is_alnum(int64_t c) {
    return el_char_is_alpha(c) || el_char_is_digit(c);
}

static inline bool el_char_is_hex_digit(int64_t c) {
    return el_char_is_digit(c) || (c >= 'a' && c <= 'f') || (c >= 'A' && c <= 'F');
}

static inline bool el_char_is_whitespace(int64_t c) {
    return c == ' ' || c == '\t' || c == '\n' || c == '\r' || c == '\v' || c == '\f';
}

static inline bool el_char_is_upper(int64_t c) {
    return c >= 'A' && c <= 'Z';
}

static inline bool el_char_is_lower(int64_t c) {
    return c >= 'a' && c <= 'z';
}

static inline int64_t el_char_to_lower(int64_t c) {
    return el_char_is_upper(c) ? c + ('a' - 'A') : c;
}

static inline int64_t el_char_to_upper(int64_t c) {
    return el_char_is_lower(c) ? c - ('a' - 'A') : c;
}

static inline int64_t el_int_min(int64_t a, int64_t b) {
    return a < b ? a : b;
}

static inline int64_t el_int_max(int64_t a, int64_t b) {
    return a > b ? a : b;
}

static inline int64_t el_int_abs(int64_t x) {
    if (x == INT64_MIN) el_panic("integer overflow");
    return x < 0 ? -x : x;
}

static inline int64_t el_int_clamp(int64_t x, int64_t lo, int64_t hi) {
    if (lo > hi) el_panic("int.clamp min > max");
    if (x < lo) return lo;
    if (x > hi) return hi;
    return x;
}

static inline int el_digit_value(unsigned char c) {
    if (c >= '0' && c <= '9') return (int)(c - '0');
    if (c >= 'a' && c <= 'z') return (int)(c - 'a' + 10);
    if (c >= 'A' && c <= 'Z') return (int)(c - 'A' + 10);
    return -1;
}

static inline bool el_parse_u64_radix_raw(ElStrView v, int64_t radix, uint64_t limit, uint64_t* out) {
    if (radix < 2 || radix > 36 || !v.data || v.len <= 0) return false;
    uint64_t r = (uint64_t)radix;
    uint64_t acc = 0;
    for (int64_t i = 0; i < v.len; i++) {
        int dv = el_digit_value((unsigned char)v.data[i]);
        if (dv < 0 || (uint64_t)dv >= r) return false;
        uint64_t d = (uint64_t)dv;
        if (acc > (limit - d) / r) return false;
        acc = acc * r + d;
    }
    *out = acc;
    return true;
}

static inline bool el_parse_u64_raw(ElStrView v, uint64_t* out) {
    return el_parse_u64_radix_raw(v, 10, UINT64_MAX, out);
}

static inline bool el_parse_u64_hex_raw(ElStrView v, uint64_t* out) {
    if (!v.data || v.len <= 0) return false;
    if (v.len >= 2 && v.data[0] == '0' && (v.data[1] == 'x' || v.data[1] == 'X')) {
        v.data += 2;
        v.len -= 2;
    }
    return el_parse_u64_radix_raw(v, 16, UINT64_MAX, out);
}

static inline bool el_parse_int_radix_raw(ElStrView v, int64_t radix, int64_t* out) {
    if (radix < 2 || radix > 36 || !v.data || v.len <= 0) return false;
    bool neg = false;
    if (v.data[0] == '-') {
        neg = true;
        v.data++;
        v.len--;
    }
    uint64_t limit = neg ? ((uint64_t)INT64_MAX + 1ULL) : (uint64_t)INT64_MAX;
    uint64_t acc = 0;
    if (!el_parse_u64_radix_raw(v, radix, limit, &acc)) return false;
    if (neg) {
        if (acc == (uint64_t)INT64_MAX + 1ULL) *out = INT64_MIN;
        else *out = -(int64_t)acc;
    } else {
        *out = (int64_t)acc;
    }
    return true;
}

static inline bool el_parse_hex_raw(ElStrView v, int64_t* out) {
    if (!v.data || v.len <= 0) return false;
    bool neg = false;
    if (v.data[0] == '-') {
        neg = true;
        v.data++;
        v.len--;
    }
    if (v.len >= 2 && v.data[0] == '0' && (v.data[1] == 'x' || v.data[1] == 'X')) {
        v.data += 2;
        v.len -= 2;
    }
    uint64_t limit = neg ? ((uint64_t)INT64_MAX + 1ULL) : (uint64_t)INT64_MAX;
    uint64_t acc = 0;
    if (!el_parse_u64_radix_raw(v, 16, limit, &acc)) return false;
    if (neg) {
        if (acc == (uint64_t)INT64_MAX + 1ULL) *out = INT64_MIN;
        else *out = -(int64_t)acc;
    } else {
        *out = (int64_t)acc;
    }
    return true;
}

static inline double el_float_min(double a, double b) {
    if (a != a) return b;
    if (b != b) return a;
    return a < b ? a : b;
}

static inline double el_float_max(double a, double b) {
    if (a != a) return b;
    if (b != b) return a;
    return a > b ? a : b;
}

static inline double el_float_abs(double x) {
    return x < 0.0 ? -x : (x == 0.0 ? 0.0 : x);
}

static inline double el_float_clamp(double x, double lo, double hi) {
    if (lo > hi) el_panic("float.clamp min > max");
    if (x < lo) return lo;
    if (x > hi) return hi;
    return x;
}

static inline double el_float_sqrt(double x) {
    return sqrt(x);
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

typedef struct {
    uint8_t* data;
    size_t used;
    size_t cap;
} ElArenaChunk;

typedef struct {
    void (*drop_fn)(void*);
    void* ptr;
    size_t count;
    size_t stride;
} ElArenaDrop;

typedef struct {
    size_t chunk_idx;
    size_t chunk_used;
    size_t drop_len;
    size_t bytes_used;
} ElArenaCheckpoint;

typedef struct {
    ElArenaChunk* chunks;
    size_t chunk_len;
    size_t chunk_cap;
    size_t cur_chunk;
    ElArenaDrop* drops;
    size_t drop_len;
    size_t drop_cap;
    ElArenaCheckpoint* checkpoints;
    size_t cp_len;
    size_t cp_cap;
    uint64_t* scope_gens;
    uint32_t depth;
    uint32_t scope_gen_cap;
    uint64_t id;
    uint64_t next_gen;
    uint32_t next_seq;
    size_t default_chunk_cap;
    size_t bytes_used;
    size_t bytes_allocated;
    bool fixed;
} ElArena;

typedef struct {
    const char* ptr;
    int64_t len;
    uint64_t arena_id;
    uint64_t gen;
    uint32_t depth;
    uint32_t seq;
} ElArenaStr;

typedef struct {
    uint64_t arena_id;
    uint64_t gen;
    uint32_t depth;
} ElArenaMark;

#ifdef EL_SHARD_HEADER
extern pthread_mutex_t el_arena_id_mu;
extern uint64_t el_arena_id_counter;
#else
static pthread_mutex_t el_arena_id_mu = PTHREAD_MUTEX_INITIALIZER;
static uint64_t el_arena_id_counter = 0;
#endif

static inline uint64_t el_arena_next_id(void) {
    pthread_mutex_lock(&el_arena_id_mu);
    uint64_t id = ++el_arena_id_counter;
    pthread_mutex_unlock(&el_arena_id_mu);
    return id;
}

static inline size_t el_arena_align_up(size_t n, size_t align) {
    if (align <= 1) return n;
    size_t rem = n % align;
    if (rem == 0) return n;
    size_t add = align - rem;
    if (n > SIZE_MAX - add) return SIZE_MAX;
    return n + add;
}

static inline bool el_arena_is_valid_scope(
    const ElArena* a,
    uint64_t arena_id,
    uint64_t gen,
    uint32_t depth
) {
    return a && a->id != 0 && arena_id == a->id && depth <= a->depth && a->scope_gens && a->scope_gens[depth] == gen;
}

static inline void el_arena_run_drops(ElArena* a, size_t target_len) {
    while (a->drop_len > target_len) {
        ElArenaDrop d = a->drops[a->drop_len - 1];
        a->drop_len--;
        for (size_t k = d.count; k > 0; k--) {
            d.drop_fn((uint8_t*)d.ptr + (k - 1) * d.stride);
        }
    }
}

static inline void el_arena_register_drop(
    ElArena* a,
    void (*drop_fn)(void*),
    void* ptr,
    size_t count,
    size_t stride
) {
    if (count == 0) return;
    if (a->drop_len == a->drop_cap) {
        size_t new_cap = a->drop_cap == 0 ? 16 : a->drop_cap * 2;
        ElArenaDrop* nd = (ElArenaDrop*)realloc(a->drops, sizeof(ElArenaDrop) * new_cap);
        if (!nd) el_panic("out of memory");
        a->drops = nd;
        a->drop_cap = new_cap;
    }
    a->drops[a->drop_len++] = (ElArenaDrop){ drop_fn, ptr, count, stride };
}

static inline void el_arena_push_chunk(ElArena* a, size_t cap) {
    uint8_t* data = cap > 0 ? (uint8_t*)malloc(cap) : NULL;
    if (cap > 0 && !data) el_panic("out of memory");
    if (a->chunk_len == a->chunk_cap) {
        size_t new_cap = a->chunk_cap == 0 ? 4 : a->chunk_cap * 2;
        ElArenaChunk* nc = (ElArenaChunk*)realloc(a->chunks, sizeof(ElArenaChunk) * new_cap);
        if (!nc) el_panic("out of memory");
        a->chunks = nc;
        a->chunk_cap = new_cap;
    }
    a->chunks[a->chunk_len++] = (ElArenaChunk){ data, 0, cap };
    a->bytes_allocated += cap;
}

static inline ElArena el_arena_init_base(size_t default_cap, bool fixed) {
    ElArena a;
    memset(&a, 0, sizeof(a));
    a.scope_gen_cap = 16;
    a.scope_gens = (uint64_t*)calloc(a.scope_gen_cap, sizeof(uint64_t));
    if (!a.scope_gens) el_panic("out of memory");
    a.scope_gens[0] = 1;
    a.depth = 0;
    a.id = el_arena_next_id();
    a.next_gen = 1;
    a.next_seq = 0;
    a.default_chunk_cap = default_cap;
    a.fixed = fixed;
    return a;
}

static inline ElArena el_arena_new(void) {
    return el_arena_init_base(65536, false);
}

static inline ElArena el_arena_with_capacity(int64_t bytes) {
    if (bytes < 0) el_panic("arena.with_capacity negative size");
    if (bytes == 0) return el_arena_init_base(65536, false);
    ElArena a = el_arena_init_base((size_t)bytes, false);
    el_arena_push_chunk(&a, (size_t)bytes);
    return a;
}

static inline ElArena el_arena_fixed(int64_t bytes) {
    if (bytes < 0) el_panic("arena.fixed negative size");
    ElArena a = el_arena_init_base((size_t)bytes, true);
    el_arena_push_chunk(&a, (size_t)bytes);
    return a;
}

static inline void* el_arena_try_alloc_raw(ElArena* a, size_t size, size_t align) {
    if (!a || a->id == 0 || size == 0) return NULL;
    if (align == 0) align = 1;
    if (a->chunk_len == 0) {
        if (a->fixed) return NULL;
        size_t cap = size > a->default_chunk_cap ? size : a->default_chunk_cap;
        el_arena_push_chunk(a, cap);
        a->cur_chunk = 0;
    }
    ElArenaChunk* c = &a->chunks[a->cur_chunk];
    size_t off = el_arena_align_up(c->used, align);
    if (off != SIZE_MAX && off <= c->cap && size <= c->cap - off) {
        void* p = c->data + off;
        size_t delta = (off + size) - c->used;
        c->used = off + size;
        a->bytes_used += delta;
        return p;
    }
    if (a->fixed) return NULL;
    while (a->cur_chunk + 1 < a->chunk_len) {
        a->cur_chunk++;
        ElArenaChunk* wc = &a->chunks[a->cur_chunk];
        size_t woff = el_arena_align_up(wc->used, align);
        if (woff != SIZE_MAX && woff <= wc->cap && size <= wc->cap - woff) {
            void* p = wc->data + woff;
            size_t delta = (woff + size) - wc->used;
            wc->used = woff + size;
            a->bytes_used += delta;
            return p;
        }
    }
    size_t prev_cap = a->chunks[a->chunk_len - 1].cap;
    size_t new_cap = prev_cap < SIZE_MAX / 2 ? prev_cap * 2 : SIZE_MAX;
    if (new_cap < a->default_chunk_cap) new_cap = a->default_chunk_cap;
    if (new_cap < size) new_cap = size;
    el_arena_push_chunk(a, new_cap);
    a->cur_chunk = a->chunk_len - 1;
    ElArenaChunk* nc = &a->chunks[a->cur_chunk];
    nc->used = size;
    a->bytes_used += size;
    return nc->data;
}

static inline void* el_arena_alloc_raw(ElArena* a, size_t size, size_t align) {
    if (size == 0) return NULL;
    void* p = el_arena_try_alloc_raw(a, size, align);
    if (!p) el_panic("arena out of memory (fixed capacity exceeded)");
    return p;
}

static inline void el_arena_drop(ElArena* a) {
    if (!a || a->id == 0) return;
    el_arena_run_drops(a, 0);
    for (size_t i = 0; i < a->chunk_len; i++) {
        free(a->chunks[i].data);
    }
    free(a->chunks);
    free(a->drops);
    free(a->checkpoints);
    free(a->scope_gens);
    memset(a, 0, sizeof(*a));
}

static inline ElArena el_arena_clone(const ElArena* a) {
    (void)a;
    el_panic("cannot clone Arena");
    ElArena z;
    memset(&z, 0, sizeof(z));
    return z;
}

static inline ElArenaMark el_arena_mark(ElArena* a) {
    if (!a || a->id == 0) el_panic("invalid arena");
    if (a->cp_len == a->cp_cap) {
        size_t new_cap = a->cp_cap == 0 ? 8 : a->cp_cap * 2;
        ElArenaCheckpoint* ncp = (ElArenaCheckpoint*)realloc(
            a->checkpoints,
            sizeof(ElArenaCheckpoint) * new_cap
        );
        if (!ncp) el_panic("out of memory");
        a->checkpoints = ncp;
        a->cp_cap = new_cap;
    }
    size_t cur_used = a->chunk_len > 0 ? a->chunks[a->cur_chunk].used : 0;
    a->checkpoints[a->cp_len++] = (ElArenaCheckpoint){
        a->cur_chunk,
        cur_used,
        a->drop_len,
        a->bytes_used
    };
    a->depth++;
    if (a->depth >= a->scope_gen_cap) {
        uint32_t new_cap = a->scope_gen_cap * 2;
        uint64_t* ng = (uint64_t*)realloc(a->scope_gens, sizeof(uint64_t) * new_cap);
        if (!ng) el_panic("out of memory");
        a->scope_gens = ng;
        a->scope_gen_cap = new_cap;
    }
    uint64_t g = ++a->next_gen;
    a->scope_gens[a->depth] = g;
    return (ElArenaMark){ a->id, g, a->depth };
}

static inline ElNil el_arena_rewind(ElArena* a, ElArenaMark mark) {
    if (mark.depth == 0 || !el_arena_is_valid_scope(a, mark.arena_id, mark.gen, mark.depth)) {
        el_panic("stale or invalid arena mark");
    }
    ElArenaCheckpoint cp = a->checkpoints[mark.depth - 1];
    el_arena_run_drops(a, cp.drop_len);
    for (size_t k = cp.chunk_idx + 1; k <= a->cur_chunk && k < a->chunk_len; k++) {
        a->chunks[k].used = 0;
    }
    if (cp.chunk_idx < a->chunk_len) {
        a->chunks[cp.chunk_idx].used = cp.chunk_used;
    }
    a->cur_chunk = cp.chunk_idx;
    a->bytes_used = cp.bytes_used;
    a->cp_len = (size_t)(mark.depth - 1);
    a->depth = mark.depth - 1;
    return el_nil();
}

static inline ElNil el_arena_reset(ElArena* a) {
    if (!a || a->id == 0) el_panic("invalid arena");
    el_arena_run_drops(a, 0);
    for (size_t i = 0; i < a->chunk_len; i++) {
        a->chunks[i].used = 0;
    }
    a->cur_chunk = 0;
    a->bytes_used = 0;
    a->cp_len = 0;
    a->depth = 0;
    a->scope_gens[0] = ++a->next_gen;
    return el_nil();
}

static inline ElNil el_arena_clear(ElArena* a) {
    if (!a || a->id == 0) el_panic("invalid arena");
    el_arena_run_drops(a, 0);
    if (!a->fixed && a->chunk_len > 1) {
        for (size_t i = 1; i < a->chunk_len; i++) {
            free(a->chunks[i].data);
        }
        a->chunk_len = 1;
        a->bytes_allocated = a->chunks[0].cap;
    }
    if (a->chunk_len > 0) {
        a->chunks[0].used = 0;
    }
    a->cur_chunk = 0;
    a->bytes_used = 0;
    a->cp_len = 0;
    a->depth = 0;
    a->scope_gens[0] = ++a->next_gen;
    return el_nil();
}

static inline int64_t el_arena_bytes_used(const ElArena* a) {
    return a ? (int64_t)a->bytes_used : 0;
}

static inline int64_t el_arena_bytes_allocated(const ElArena* a) {
    return a ? (int64_t)a->bytes_allocated : 0;
}

static inline int64_t el_arena_chunk_count(const ElArena* a) {
    return a ? (int64_t)a->chunk_len : 0;
}

static inline bool el_arena_try_alloc_str_raw(ElArena* a, ElStrView s, ElArenaStr* out) {
    if (!a || a->id == 0) return false;
    if (s.len <= 0) {
        *out = (ElArenaStr){ "", 0, a->id, a->scope_gens[a->depth], a->depth, ++a->next_seq };
        return true;
    }
    size_t len = (size_t)s.len;
    char* dst = (char*)el_arena_try_alloc_raw(a, len + 1, 1);
    if (!dst) return false;
    if (s.data) memcpy(dst, s.data, len);
    dst[len] = '\0';
    *out = (ElArenaStr){ dst, s.len, a->id, a->scope_gens[a->depth], a->depth, ++a->next_seq };
    return true;
}

static inline ElArenaStr el_arena_alloc_str(ElArena* a, ElStrView s) {
    ElArenaStr out;
    if (!el_arena_try_alloc_str_raw(a, s, &out)) {
        el_panic("arena out of memory (fixed capacity exceeded)");
    }
    return out;
}

static inline ElArenaStr el_arena_concat_str(ElArena* a, ElStrView left, ElStrView right) {
    if (!a || a->id == 0) el_panic("invalid arena");
    size_t llen = left.len > 0 ? (size_t)left.len : 0;
    size_t rlen = right.len > 0 ? (size_t)right.len : 0;
    if (llen > (size_t)INT64_MAX - rlen - 1) el_panic("out of memory");
    size_t total = llen + rlen;
    if (total == 0) {
        return (ElArenaStr){ "", 0, a->id, a->scope_gens[a->depth], a->depth, ++a->next_seq };
    }
    char* dst = (char*)el_arena_alloc_raw(a, total + 1, 1);
    if (llen > 0 && left.data) memcpy(dst, left.data, llen);
    if (rlen > 0 && right.data) memcpy(dst + llen, right.data, rlen);
    dst[total] = '\0';
    return (ElArenaStr){ dst, (int64_t)total, a->id, a->scope_gens[a->depth], a->depth, ++a->next_seq };
}

static inline ElStrView el_arena_str_view(const ElArena* a, ElArenaStr s) {
    if (!el_arena_is_valid_scope(a, s.arena_id, s.gen, s.depth)) {
        el_panic("stale or invalid arena string");
    }
    return (ElStrView){ s.len > 0 ? s.ptr : NULL, s.len };
}

static inline void el_arena_debug_into(ElString* out, const ElArena* a) {
    (void)a;
    el_string_push_cstr(out, "<Arena>");
}

static inline ElString el_arena_debug(const ElArena* a) {
    ElString out = { NULL, 0, 0 };
    el_arena_debug_into(&out, a);
    return out;
}

static inline bool el_arena_str_eq(const ElArenaStr* a, const ElArenaStr* b) {
    bool same_buf = a->len == 0 ? b->len == 0 : (a->len == b->len && a->ptr == b->ptr);
    return same_buf && a->arena_id == b->arena_id && a->gen == b->gen && a->depth == b->depth;
}

static inline uint64_t el_arena_str_hash(const ElArenaStr* s) {
    uint64_t h = el_u64_hash(s->len == 0 ? 0ULL : (uint64_t)(uintptr_t)s->ptr);
    h = el_hash_combine(h, el_int_hash(s->len));
    h = el_hash_combine(h, el_u64_hash(s->arena_id));
    h = el_hash_combine(h, el_u64_hash(s->gen));
    return el_hash_combine(h, el_u64_hash((uint64_t)s->depth));
}

static inline void el_arena_str_debug_into(ElString* out, const ElArenaStr* s) {
    if (!s) {
        el_string_push_cstr(out, "ArenaStr(0:0)");
        return;
    }
    el_string_push_cstr(out, "ArenaStr(");
    el_debug_append_u64(out, (uint64_t)s->seq);
    el_string_push_cstr(out, ":");
    el_debug_append_u64(out, s->gen);
    el_string_push_cstr(out, ")");
}

static inline ElString el_arena_str_debug(const ElArenaStr* s) {
    ElString out = { NULL, 0, 0 };
    el_arena_str_debug_into(&out, s);
    return out;
}

static inline bool el_arena_mark_eq(const ElArenaMark* a, const ElArenaMark* b) {
    return a->arena_id == b->arena_id && a->gen == b->gen && a->depth == b->depth;
}

static inline uint64_t el_arena_mark_hash(const ElArenaMark* m) {
    uint64_t h = el_u64_hash(m->arena_id);
    h = el_hash_combine(h, el_u64_hash(m->gen));
    return el_hash_combine(h, el_u64_hash((uint64_t)m->depth));
}

static inline void el_arena_mark_debug_into(ElString* out, const ElArenaMark* m) {
    if (!m) {
        el_string_push_cstr(out, "ArenaMark(0:0)");
        return;
    }
    el_string_push_cstr(out, "ArenaMark(");
    el_debug_append_u64(out, (uint64_t)m->depth);
    el_string_push_cstr(out, ":");
    el_debug_append_u64(out, m->gen);
    el_string_push_cstr(out, ")");
}

static inline ElString el_arena_mark_debug(const ElArenaMark* m) {
    ElString out = { NULL, 0, 0 };
    el_arena_mark_debug_into(&out, m);
    return out;
}

static inline int8_t el_add_i8(int8_t a, int8_t b) {
    int64_t r = (int64_t)a + (int64_t)b;
    if (r < INT8_MIN || r > INT8_MAX) el_panic("integer overflow");
    return (int8_t)r;
}
static inline int8_t el_sub_i8(int8_t a, int8_t b) {
    int64_t r = (int64_t)a - (int64_t)b;
    if (r < INT8_MIN || r > INT8_MAX) el_panic("integer overflow");
    return (int8_t)r;
}
static inline int8_t el_mul_i8(int8_t a, int8_t b) {
    int64_t r = (int64_t)a * (int64_t)b;
    if (r < INT8_MIN || r > INT8_MAX) el_panic("integer overflow");
    return (int8_t)r;
}
static inline int8_t el_div_i8(int8_t a, int8_t b) {
    if (b == 0) el_panic("division by zero");
    if (a == INT8_MIN && b == -1) el_panic("integer overflow");
    return (int8_t)(a / b);
}
static inline int8_t el_mod_i8(int8_t a, int8_t b) {
    if (b == 0) el_panic("division by zero");
    if (a == INT8_MIN && b == -1) el_panic("integer overflow");
    return (int8_t)(a % b);
}
static inline int8_t el_neg_i8(int8_t a) {
    if (a == INT8_MIN) el_panic("integer overflow");
    return (int8_t)(-a);
}

static inline int16_t el_add_i16(int16_t a, int16_t b) {
    int64_t r = (int64_t)a + (int64_t)b;
    if (r < INT16_MIN || r > INT16_MAX) el_panic("integer overflow");
    return (int16_t)r;
}
static inline int16_t el_sub_i16(int16_t a, int16_t b) {
    int64_t r = (int64_t)a - (int64_t)b;
    if (r < INT16_MIN || r > INT16_MAX) el_panic("integer overflow");
    return (int16_t)r;
}
static inline int16_t el_mul_i16(int16_t a, int16_t b) {
    int64_t r = (int64_t)a * (int64_t)b;
    if (r < INT16_MIN || r > INT16_MAX) el_panic("integer overflow");
    return (int16_t)r;
}
static inline int16_t el_div_i16(int16_t a, int16_t b) {
    if (b == 0) el_panic("division by zero");
    if (a == INT16_MIN && b == -1) el_panic("integer overflow");
    return (int16_t)(a / b);
}
static inline int16_t el_mod_i16(int16_t a, int16_t b) {
    if (b == 0) el_panic("division by zero");
    if (a == INT16_MIN && b == -1) el_panic("integer overflow");
    return (int16_t)(a % b);
}
static inline int16_t el_neg_i16(int16_t a) {
    if (a == INT16_MIN) el_panic("integer overflow");
    return (int16_t)(-a);
}

static inline int32_t el_add_i32(int32_t a, int32_t b) {
    int64_t r = (int64_t)a + (int64_t)b;
    if (r < INT32_MIN || r > INT32_MAX) el_panic("integer overflow");
    return (int32_t)r;
}
static inline int32_t el_sub_i32(int32_t a, int32_t b) {
    int64_t r = (int64_t)a - (int64_t)b;
    if (r < INT32_MIN || r > INT32_MAX) el_panic("integer overflow");
    return (int32_t)r;
}
static inline int32_t el_mul_i32(int32_t a, int32_t b) {
    int64_t r = (int64_t)a * (int64_t)b;
    if (r < INT32_MIN || r > INT32_MAX) el_panic("integer overflow");
    return (int32_t)r;
}
static inline int32_t el_div_i32(int32_t a, int32_t b) {
    if (b == 0) el_panic("division by zero");
    if (a == INT32_MIN && b == -1) el_panic("integer overflow");
    return a / b;
}
static inline int32_t el_mod_i32(int32_t a, int32_t b) {
    if (b == 0) el_panic("division by zero");
    if (a == INT32_MIN && b == -1) el_panic("integer overflow");
    return a % b;
}
static inline int32_t el_neg_i32(int32_t a) {
    if (a == INT32_MIN) el_panic("integer overflow");
    return -a;
}

static inline int64_t el_add_i64(int64_t a, int64_t b) {
    if ((b > 0 && a > INT64_MAX - b) || (b < 0 && a < INT64_MIN - b)) {
        el_panic("integer overflow");
    }
    return a + b;
}
static inline int64_t el_sub_i64(int64_t a, int64_t b) {
    if ((b < 0 && a > INT64_MAX + b) || (b > 0 && a < INT64_MIN + b)) {
        el_panic("integer overflow");
    }
    return a - b;
}
static inline int64_t el_mul_i64(int64_t a, int64_t b) {
    if (a > 0) {
        if (b > 0) {
            if (a > INT64_MAX / b) el_panic("integer overflow");
        } else if (b < 0) {
            if (b < INT64_MIN / a) el_panic("integer overflow");
        }
    } else if (a < 0) {
        if (b > 0) {
            if (a < INT64_MIN / b) el_panic("integer overflow");
        } else if (b < 0) {
            if (b < INT64_MAX / a) el_panic("integer overflow");
        }
    }
    return a * b;
}
static inline int64_t el_div_i64(int64_t a, int64_t b) {
    if (b == 0) el_panic("division by zero");
    if (a == INT64_MIN && b == -1) el_panic("integer overflow");
    return a / b;
}
static inline int64_t el_mod_i64(int64_t a, int64_t b) {
    if (b == 0) el_panic("division by zero");
    if (a == INT64_MIN && b == -1) el_panic("integer overflow");
    return a % b;
}
static inline int64_t el_neg_i64(int64_t a) {
    if (a == INT64_MIN) el_panic("integer overflow");
    return -a;
}

static inline uint8_t el_add_u8(uint8_t a, uint8_t b) {
    uint64_t r = (uint64_t)a + (uint64_t)b;
    if (r > UINT8_MAX) el_panic("integer overflow");
    return (uint8_t)r;
}
static inline uint8_t el_sub_u8(uint8_t a, uint8_t b) {
    if (a < b) el_panic("integer overflow");
    return (uint8_t)(a - b);
}
static inline uint8_t el_mul_u8(uint8_t a, uint8_t b) {
    uint64_t r = (uint64_t)a * (uint64_t)b;
    if (r > UINT8_MAX) el_panic("integer overflow");
    return (uint8_t)r;
}
static inline uint8_t el_div_u8(uint8_t a, uint8_t b) {
    if (b == 0) el_panic("division by zero");
    return (uint8_t)(a / b);
}
static inline uint8_t el_mod_u8(uint8_t a, uint8_t b) {
    if (b == 0) el_panic("division by zero");
    return (uint8_t)(a % b);
}

static inline uint16_t el_add_u16(uint16_t a, uint16_t b) {
    uint64_t r = (uint64_t)a + (uint64_t)b;
    if (r > UINT16_MAX) el_panic("integer overflow");
    return (uint16_t)r;
}
static inline uint16_t el_sub_u16(uint16_t a, uint16_t b) {
    if (a < b) el_panic("integer overflow");
    return (uint16_t)(a - b);
}
static inline uint16_t el_mul_u16(uint16_t a, uint16_t b) {
    uint64_t r = (uint64_t)a * (uint64_t)b;
    if (r > UINT16_MAX) el_panic("integer overflow");
    return (uint16_t)r;
}
static inline uint16_t el_div_u16(uint16_t a, uint16_t b) {
    if (b == 0) el_panic("division by zero");
    return (uint16_t)(a / b);
}
static inline uint16_t el_mod_u16(uint16_t a, uint16_t b) {
    if (b == 0) el_panic("division by zero");
    return (uint16_t)(a % b);
}

static inline uint32_t el_add_u32(uint32_t a, uint32_t b) {
    uint64_t r = (uint64_t)a + (uint64_t)b;
    if (r > UINT32_MAX) el_panic("integer overflow");
    return (uint32_t)r;
}
static inline uint32_t el_sub_u32(uint32_t a, uint32_t b) {
    if (a < b) el_panic("integer overflow");
    return (uint32_t)(a - b);
}
static inline uint32_t el_mul_u32(uint32_t a, uint32_t b) {
    uint64_t r = (uint64_t)a * (uint64_t)b;
    if (r > UINT32_MAX) el_panic("integer overflow");
    return (uint32_t)r;
}
static inline uint32_t el_div_u32(uint32_t a, uint32_t b) {
    if (b == 0) el_panic("division by zero");
    return a / b;
}
static inline uint32_t el_mod_u32(uint32_t a, uint32_t b) {
    if (b == 0) el_panic("division by zero");
    return a % b;
}

static inline uint64_t el_add_u64(uint64_t a, uint64_t b) {
    if (b > UINT64_MAX - a) el_panic("integer overflow");
    return a + b;
}
static inline uint64_t el_sub_u64(uint64_t a, uint64_t b) {
    if (a < b) el_panic("integer overflow");
    return a - b;
}
static inline uint64_t el_mul_u64(uint64_t a, uint64_t b) {
    if (a != 0 && b > UINT64_MAX / a) el_panic("integer overflow");
    return a * b;
}
static inline uint64_t el_div_u64(uint64_t a, uint64_t b) {
    if (b == 0) el_panic("division by zero");
    return a / b;
}
static inline uint64_t el_mod_u64(uint64_t a, uint64_t b) {
    if (b == 0) el_panic("division by zero");
    return a % b;
}

static inline bool el_path_is_abs(ElStrView p) {
    return p.len > 0 && p.data && p.data[0] == '/';
}

static inline ElString el_path_join(ElStrView a, ElStrView b) {
    if (el_path_is_abs(b) || a.len <= 0) {
        return el_str_view_to_string(b);
    }
    if (b.len <= 0) {
        return el_str_view_to_string(a);
    }
    bool need_sep = a.data[a.len - 1] != '/';
    size_t alen = (size_t)a.len;
    size_t blen = (size_t)b.len;
    size_t total = alen + (need_sep ? 1 : 0) + blen;
    char* buf = (char*)malloc(total + 1);
    if (!buf) el_panic("out of memory");
    memcpy(buf, a.data, alen);
    size_t pos = alen;
    if (need_sep) buf[pos++] = '/';
    memcpy(buf + pos, b.data, blen);
    buf[total] = '\0';
    ElString out = { buf, total, total + 1 };
    return out;
}

static inline ElStrView el_path_trim_slashes(ElStrView p) {
    int64_t end = p.len;
    while (end > 1 && p.data && p.data[end - 1] == '/') {
        end--;
    }
    ElStrView out = { end > 0 ? p.data : NULL, end };
    return out;
}

static inline ElStrView el_path_dirname(ElStrView p) {
    ElStrView t = el_path_trim_slashes(p);
    if (t.len <= 0 || !t.data) {
        ElStrView empty = { NULL, 0 };
        return empty;
    }
    int64_t slash = -1;
    for (int64_t i = t.len - 1; i >= 0; i--) {
        if (t.data[i] == '/') {
            slash = i;
            break;
        }
    }
    if (slash < 0) {
        ElStrView empty = { NULL, 0 };
        return empty;
    }
    if (slash == 0) {
        ElStrView root = { t.data, 1 };
        return root;
    }
    int64_t end = slash;
    while (end > 1 && t.data[end - 1] == '/') end--;
    ElStrView out = { t.data, end };
    return out;
}

static inline ElStrView el_path_basename(ElStrView p) {
    ElStrView t = el_path_trim_slashes(p);
    if (t.len <= 0 || !t.data || (t.len == 1 && t.data[0] == '/')) {
        ElStrView empty = { NULL, 0 };
        return empty;
    }
    int64_t slash = -1;
    for (int64_t i = t.len - 1; i >= 0; i--) {
        if (t.data[i] == '/') {
            slash = i;
            break;
        }
    }
    int64_t start = slash + 1;
    int64_t len = t.len - start;
    ElStrView out = { len > 0 ? t.data + start : NULL, len };
    return out;
}

static inline ElStrView el_path_stem(ElStrView p) {
    ElStrView b = el_path_basename(p);
    if (b.len <= 0 || !b.data) {
        ElStrView empty = { NULL, 0 };
        return empty;
    }
    if ((b.len == 1 && b.data[0] == '.') || (b.len == 2 && b.data[0] == '.' && b.data[1] == '.')) {
        return b;
    }
    int64_t dot = -1;
    for (int64_t i = b.len - 1; i > 0; i--) {
        if (b.data[i] == '.') {
            dot = i;
            break;
        }
    }
    if (dot <= 0) return b;
    ElStrView out = { b.data, dot };
    return out;
}

static inline ElStrView el_path_ext(ElStrView p) {
    ElStrView b = el_path_basename(p);
    if (b.len <= 1 || !b.data) {
        ElStrView empty = { NULL, 0 };
        return empty;
    }
    if (b.len == 2 && b.data[0] == '.' && b.data[1] == '.') {
        ElStrView empty = { NULL, 0 };
        return empty;
    }
    int64_t dot = -1;
    for (int64_t i = b.len - 1; i > 0; i--) {
        if (b.data[i] == '.') {
            dot = i;
            break;
        }
    }
    if (dot <= 0 || dot + 1 >= b.len) {
        ElStrView empty = { NULL, 0 };
        return empty;
    }
    ElStrView out = { b.data + dot + 1, b.len - dot - 1 };
    return out;
}

static inline ElString el_path_normalize(ElStrView p) {
    bool is_abs = el_path_is_abs(p);
    if (p.len <= 0 || !p.data) return el_string_from_cstr(".");
    ElStrView* segs = NULL;
    size_t seg_len = 0;
    size_t seg_cap = 0;
    int64_t i = 0;
    while (i < p.len) {
        while (i < p.len && p.data[i] == '/') i++;
        if (i >= p.len) break;
        int64_t start = i;
        while (i < p.len && p.data[i] != '/') i++;
        int64_t len = i - start;
        if (len == 1 && p.data[start] == '.') {
            continue;
        }
        if (len == 2 && p.data[start] == '.' && p.data[start + 1] == '.') {
            if (seg_len > 0 && !(segs[seg_len - 1].len == 2 && memcmp(segs[seg_len - 1].data, "..", 2) == 0)) {
                seg_len--;
                continue;
            }
            if (is_abs) continue;
        }
        if (seg_len == seg_cap) {
            seg_cap = seg_cap == 0 ? 16 : seg_cap * 2;
            ElStrView* next = (ElStrView*)realloc(segs, seg_cap * sizeof(ElStrView));
            if (!next) el_panic("out of memory");
            segs = next;
        }
        ElStrView seg = { p.data + start, len };
        segs[seg_len++] = seg;
    }
    ElString out = { NULL, 0, 0 };
    if (seg_len == 0) {
        free(segs);
        return el_string_from_cstr(is_abs ? "/" : ".");
    }
    if (is_abs) el_string_push_byte(&out, '/');
    for (size_t k = 0; k < seg_len; k++) {
        if (k > 0) el_string_push_byte(&out, '/');
        el_string_push(&out, segs[k]);
    }
    free(segs);
    return out;
}

static inline ElNil el_io_eprint(ElStrView s) {
    if (s.data && s.len > 0) {
        fwrite(s.data, 1, (size_t)s.len, stderr);
    }
    return el_nil();
}

static inline bool el_io_read_line_raw(ElString* out) {
    size_t cap = 64;
    size_t len = 0;
    char* buf = (char*)malloc(cap);
    if (!buf) el_panic("out of memory");
    int ch;
    while ((ch = fgetc(stdin)) != EOF) {
        if (ch == '\n') break;
        if (len + 1 >= cap) {
            cap *= 2;
            char* nb = (char*)realloc(buf, cap);
            if (!nb) el_panic("out of memory");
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
    out->data = buf;
    out->len = len;
    out->cap = cap;
    return true;
}

static inline bool el_io_read_all_stdin_raw(ElString* out, ElString* out_err) {
    size_t cap = 4096;
    size_t len = 0;
    char* buf = (char*)malloc(cap);
    if (!buf) el_panic("out of memory");
    while (1) {
        if (len + 1 >= cap) {
            cap *= 2;
            char* nb = (char*)realloc(buf, cap);
            if (!nb) el_panic("out of memory");
            buf = nb;
        }
        size_t n = fread(buf + len, 1, cap - 1 - len, stdin);
        len += n;
        if (n == 0) {
            if (ferror(stdin)) {
                free(buf);
                *out_err = el_string_from_cstr(strerror(errno));
                return false;
            }
            break;
        }
    }
    buf[len] = '\0';
    out->data = buf;
    out->len = len;
    out->cap = cap;
    return true;
}

static inline bool el_fs_is_file(ElStrView path) {
    char stack_buf[512];
    char* p = el_str_view_to_cpath(path, stack_buf, sizeof(stack_buf));
    if (!p) return false;
    struct stat st;
    bool ok = stat(p, &st) == 0 && S_ISREG(st.st_mode);
    if (p != stack_buf) free(p);
    return ok;
}

static inline bool el_fs_mkdir_raw(ElStrView path, ElString* out_err) {
    char stack_buf[512];
    char* p = el_str_view_to_cpath(path, stack_buf, sizeof(stack_buf));
    if (!p) {
        *out_err = el_string_from_cstr("path contains null byte");
        return false;
    }
    bool ok = mkdir(p, 0755) == 0;
    if (!ok) *out_err = el_string_from_cstr(strerror(errno));
    if (p != stack_buf) free(p);
    return ok;
}

static inline bool el_fs_mkdir_all_raw(ElStrView path, ElString* out_err) {
    if (path.len <= 0) return true;
    char stack_buf[512];
    char* p = el_str_view_to_cpath(path, stack_buf, sizeof(stack_buf));
    if (!p) {
        *out_err = el_string_from_cstr("path contains null byte");
        return false;
    }
    size_t plen = strlen(p);
    char* mut_p = (char*)malloc(plen + 1);
    if (!mut_p) el_panic("out of memory");
    memcpy(mut_p, p, plen + 1);
    if (p != stack_buf) free(p);
    for (size_t i = 1; i <= plen; i++) {
        if (mut_p[i] == '/' || mut_p[i] == '\0') {
            char saved = mut_p[i];
            mut_p[i] = '\0';
            if (strcmp(mut_p, "/") != 0 && strcmp(mut_p, ".") != 0) {
                if (mkdir(mut_p, 0755) != 0) {
                    if (errno == EEXIST) {
                        struct stat st;
                        if (stat(mut_p, &st) != 0 || !S_ISDIR(st.st_mode)) {
                            *out_err = el_string_from_cstr(strerror(ENOTDIR));
                            free(mut_p);
                            return false;
                        }
                    } else {
                        *out_err = el_string_from_cstr(strerror(errno));
                        free(mut_p);
                        return false;
                    }
                }
            }
            mut_p[i] = saved;
        }
    }
    free(mut_p);
    return true;
}

static inline bool el_fs_remove_raw(ElStrView path, ElString* out_err) {
    char stack_buf[512];
    char* p = el_str_view_to_cpath(path, stack_buf, sizeof(stack_buf));
    if (!p) {
        *out_err = el_string_from_cstr("path contains null byte");
        return false;
    }
    bool ok = unlink(p) == 0;
    if (!ok && (errno == EISDIR || errno == EPERM)) {
        ok = rmdir(p) == 0;
    }
    if (!ok) *out_err = el_string_from_cstr(strerror(errno));
    if (p != stack_buf) free(p);
    return ok;
}

static inline bool el_fs_remove_all_cstr(const char* p, ElString* out_err) {
    struct stat st;
    if (lstat(p, &st) != 0) {
        *out_err = el_string_from_cstr(strerror(errno));
        return false;
    }
    if (!S_ISDIR(st.st_mode)) {
        if (unlink(p) != 0) {
            *out_err = el_string_from_cstr(strerror(errno));
            return false;
        }
        return true;
    }
    DIR* d = opendir(p);
    if (!d) {
        *out_err = el_string_from_cstr(strerror(errno));
        return false;
    }
    size_t plen = strlen(p);
    struct dirent* ent;
    while ((ent = readdir(d)) != NULL) {
        if (strcmp(ent->d_name, ".") == 0 || strcmp(ent->d_name, "..") == 0) continue;
        size_t nlen = strlen(ent->d_name);
        char* child = (char*)malloc(plen + 1 + nlen + 1);
        if (!child) el_panic("out of memory");
        memcpy(child, p, plen);
        size_t pos = plen;
        if (pos == 0 || child[pos - 1] != '/') child[pos++] = '/';
        memcpy(child + pos, ent->d_name, nlen + 1);
        bool ok = el_fs_remove_all_cstr(child, out_err);
        free(child);
        if (!ok) {
            closedir(d);
            return false;
        }
    }
    closedir(d);
    if (rmdir(p) != 0) {
        *out_err = el_string_from_cstr(strerror(errno));
        return false;
    }
    return true;
}

static inline bool el_fs_remove_all_raw(ElStrView path, ElString* out_err) {
    char stack_buf[512];
    char* p = el_str_view_to_cpath(path, stack_buf, sizeof(stack_buf));
    if (!p) {
        *out_err = el_string_from_cstr("path contains null byte");
        return false;
    }
    bool ok = el_fs_remove_all_cstr(p, out_err);
    if (p != stack_buf) free(p);
    return ok;
}

static inline bool el_fs_rename_raw(ElStrView from, ElStrView to, ElString* out_err) {
    char s1[512];
    char s2[512];
    char* p1 = el_str_view_to_cpath(from, s1, sizeof(s1));
    if (!p1) {
        *out_err = el_string_from_cstr("path contains null byte");
        return false;
    }
    char* p2 = el_str_view_to_cpath(to, s2, sizeof(s2));
    if (!p2) {
        if (p1 != s1) free(p1);
        *out_err = el_string_from_cstr("path contains null byte");
        return false;
    }
    bool ok = rename(p1, p2) == 0;
    if (!ok) *out_err = el_string_from_cstr(strerror(errno));
    if (p1 != s1) free(p1);
    if (p2 != s2) free(p2);
    return ok;
}

static inline bool el_fs_append_raw(ElStrView path, ElStrView content, ElString* out_err) {
    char stack_buf[512];
    char* p = el_str_view_to_cpath(path, stack_buf, sizeof(stack_buf));
    if (!p) {
        *out_err = el_string_from_cstr("path contains null byte");
        return false;
    }
    int fd = open(p, O_WRONLY | O_CREAT | O_APPEND, 0644);
    if (p != stack_buf) free(p);
    if (fd < 0) {
        *out_err = el_string_from_cstr(strerror(errno));
        return false;
    }
    size_t written = 0;
    size_t total = content.len > 0 ? (size_t)content.len : 0;
    while (written < total) {
        ssize_t n = write(fd, content.data + written, total - written);
        if (n < 0) {
            if (errno == EINTR) continue;
            *out_err = el_string_from_cstr(strerror(errno));
            close(fd);
            return false;
        }
        written += (size_t)n;
    }
    close(fd);
    return true;
}

static inline bool el_fs_canonicalize_raw(ElStrView path, ElString* out, ElString* out_err) {
    char stack_buf[512];
    char* p = el_str_view_to_cpath(path, stack_buf, sizeof(stack_buf));
    if (!p) {
        *out_err = el_string_from_cstr("path contains null byte");
        return false;
    }
    char* rp = realpath(p, NULL);
    if (p != stack_buf) free(p);
    if (!rp) {
        *out_err = el_string_from_cstr(strerror(errno));
        return false;
    }
    *out = el_string_from_cstr(rp);
    free(rp);
    return true;
}

static inline bool el_os_env_get_raw(ElStrView name, ElString* out) {
    char stack_buf[256];
    char* p = el_str_view_to_cpath(name, stack_buf, sizeof(stack_buf));
    if (!p) return false;
    const char* val = getenv(p);
    if (p != stack_buf) free(p);
    if (!val) return false;
    *out = el_string_from_cstr(val);
    return true;
}

static inline bool el_os_cwd_raw(ElString* out, ElString* out_err) {
    size_t cap = 512;
    char* buf = (char*)malloc(cap);
    if (!buf) el_panic("out of memory");
    while (!getcwd(buf, cap)) {
        if (errno != ERANGE) {
            *out_err = el_string_from_cstr(strerror(errno));
            free(buf);
            return false;
        }
        cap *= 2;
        char* nb = (char*)realloc(buf, cap);
        if (!nb) el_panic("out of memory");
        buf = nb;
    }
    size_t len = strlen(buf);
    out->data = buf;
    out->len = len;
    out->cap = cap;
    return true;
}

static inline ElString el_os_temp_dir(void) {
    const char* td = getenv("TMPDIR");
    if (!td || !*td) td = "/tmp";
    return el_string_from_cstr(td);
}

static inline int64_t el_os_pid(void) {
    return (int64_t)getpid();
}

static inline void el_drain_fd_into(int fd, ElString* out, bool* open_flag) {
    char buf[4096];
    while (1) {
        ssize_t n = read(fd, buf, sizeof(buf));
        if (n > 0) {
            ElStrView chunk = { buf, (int64_t)n };
            el_string_push(out, chunk);
        } else if (n == 0) {
            *open_flag = false;
            break;
        } else {
            if (errno == EINTR) continue;
            if (errno == EAGAIN || errno == EWOULDBLOCK) break;
            *open_flag = false;
            break;
        }
    }
}

static inline bool el_os_exec_capture_raw(
    ElStrView cmd,
    const ElString* argv_items,
    size_t arg_count,
    int64_t* out_code,
    ElString* out_stdout,
    ElString* out_stderr,
    ElString* out_err
) {
    char stack_buf[512];
    char* c = el_str_view_to_cpath(cmd, stack_buf, sizeof(stack_buf));
    if (!c) {
        *out_err = el_string_from_cstr("path contains null byte");
        return false;
    }
    char** exec_argv = (char**)malloc(sizeof(char*) * (arg_count + 2));
    if (!exec_argv) el_panic("out of memory");
    exec_argv[0] = c;
    for (size_t i = 0; i < arg_count; i++) {
        exec_argv[i + 1] = argv_items[i].data ? argv_items[i].data : (char*)"";
    }
    exec_argv[arg_count + 1] = NULL;

    int out_pipe[2] = { -1, -1 };
    int err_pipe[2] = { -1, -1 };
    int exec_pipe[2] = { -1, -1 };
    if (pipe(out_pipe) != 0 || pipe(err_pipe) != 0 || pipe(exec_pipe) != 0) {
        *out_err = el_string_from_cstr(strerror(errno));
        if (out_pipe[0] >= 0) { close(out_pipe[0]); close(out_pipe[1]); }
        if (err_pipe[0] >= 0) { close(err_pipe[0]); close(err_pipe[1]); }
        if (exec_pipe[0] >= 0) { close(exec_pipe[0]); close(exec_pipe[1]); }
        free(exec_argv);
        if (c != stack_buf) free(c);
        return false;
    }
    fcntl(exec_pipe[1], F_SETFD, FD_CLOEXEC);

    pid_t pid = fork();
    if (pid < 0) {
        *out_err = el_string_from_cstr(strerror(errno));
        close(out_pipe[0]); close(out_pipe[1]);
        close(err_pipe[0]); close(err_pipe[1]);
        close(exec_pipe[0]); close(exec_pipe[1]);
        free(exec_argv);
        if (c != stack_buf) free(c);
        return false;
    }
    if (pid == 0) {
        close(out_pipe[0]);
        close(err_pipe[0]);
        close(exec_pipe[0]);
        dup2(out_pipe[1], STDOUT_FILENO);
        dup2(err_pipe[1], STDERR_FILENO);
        close(out_pipe[1]);
        close(err_pipe[1]);
        execvp(c, exec_argv);
        int child_err = errno;
        ssize_t ignored = write(exec_pipe[1], &child_err, sizeof(child_err));
        (void)ignored;
        close(exec_pipe[1]);
        _exit(127);
    }

    close(out_pipe[1]);
    close(err_pipe[1]);
    close(exec_pipe[1]);
    free(exec_argv);
    if (c != stack_buf) free(c);

    int exec_errno = 0;
    ssize_t en = read(exec_pipe[0], &exec_errno, sizeof(exec_errno));
    close(exec_pipe[0]);
    if (en == (ssize_t)sizeof(exec_errno)) {
        close(out_pipe[0]);
        close(err_pipe[0]);
        int st = 0;
        waitpid(pid, &st, 0);
        *out_err = el_string_from_cstr(strerror(exec_errno));
        return false;
    }

    fcntl(out_pipe[0], F_SETFL, O_NONBLOCK);
    fcntl(err_pipe[0], F_SETFL, O_NONBLOCK);
    *out_stdout = el_string_from_cstr("");
    *out_stderr = el_string_from_cstr("");
    bool out_open = true;
    bool err_open = true;
    while (out_open || err_open) {
        struct pollfd fds[2];
        nfds_t nfds = 0;
        int out_slot = -1;
        int err_slot = -1;
        if (out_open) {
            out_slot = (int)nfds;
            fds[nfds].fd = out_pipe[0];
            fds[nfds].events = POLLIN;
            fds[nfds].revents = 0;
            nfds++;
        }
        if (err_open) {
            err_slot = (int)nfds;
            fds[nfds].fd = err_pipe[0];
            fds[nfds].events = POLLIN;
            fds[nfds].revents = 0;
            nfds++;
        }
        int pr = poll(fds, nfds, -1);
        if (pr < 0) {
            if (errno == EINTR) continue;
            break;
        }
        if (out_slot >= 0 && (fds[out_slot].revents & (POLLIN | POLLHUP | POLLERR))) {
            el_drain_fd_into(out_pipe[0], out_stdout, &out_open);
        }
        if (err_slot >= 0 && (fds[err_slot].revents & (POLLIN | POLLHUP | POLLERR))) {
            el_drain_fd_into(err_pipe[0], out_stderr, &err_open);
        }
    }
    close(out_pipe[0]);
    close(err_pipe[0]);

    int status = 0;
    if (waitpid(pid, &status, 0) < 0) {
        el_string_drop(out_stdout);
        el_string_drop(out_stderr);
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
    el_string_drop(out_stdout);
    el_string_drop(out_stderr);
    *out_err = el_string_from_cstr("process terminated abnormally");
    return false;
}

static inline ElNil el_time_sleep_ms(int64_t ms) {
    if (ms <= 0) return el_nil();
    struct timespec ts;
    ts.tv_sec = ms / 1000;
    ts.tv_nsec = (ms % 1000) * 1000000L;
    while (nanosleep(&ts, &ts) == -1 && errno == EINTR) {}
    return el_nil();
}

#endif
