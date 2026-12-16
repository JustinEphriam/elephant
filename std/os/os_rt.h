#ifndef EL_STD_OS_RT_H
#define EL_STD_OS_RT_H

#include <errno.h>
#include <fcntl.h>
#include <limits.h>
#include <poll.h>
#include <stdbool.h>
#include <stdint.h>
#include <stdio.h>
#include <stdlib.h>
#include <string.h>
#include <sys/wait.h>
#include <unistd.h>

static inline void el_std_os_free(void* p) {
    free(p);
}

static inline char* el_std_os_dup_cstr(const char* s, int64_t* out_len) {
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

static inline void el_std_os_set_err(uint64_t* meta, const char* msg) {
    int64_t elen = 0;
    char* ebuf = el_std_os_dup_cstr(msg, &elen);
    meta[0] = (uint64_t)(uintptr_t)ebuf;
    meta[1] = (uint64_t)elen;
}

static inline char* el_std_os_to_cstr(const void* ptr, int64_t len, char* stack_buf, size_t stack_cap) {
    if (len < 0) return NULL;
    if (len == 0) {
        if (stack_cap == 0) return NULL;
        stack_buf[0] = '\0';
        return stack_buf;
    }
    size_t ulen = (size_t)len;
    if (!ptr || memchr(ptr, '\0', ulen) != NULL) return NULL;
    char* buf = ulen < stack_cap ? stack_buf : (char*)malloc(ulen + 1);
    if (!buf) {
        fprintf(stderr, "elephant panic: out of memory\n");
        exit(1);
    }
    memcpy(buf, ptr, ulen);
    buf[ulen] = '\0';
    return buf;
}

static inline int64_t el_std_os_argc(void) {
    return (int64_t)el_argc;
}

static inline const char* el_std_os_argv(int64_t idx) {
    if (idx < 0 || idx >= (int64_t)el_argc || !el_argv) return NULL;
    return el_argv[idx];
}

static inline void el_std_os_free_argv(char** exec_argv, size_t count) {
    if (!exec_argv) return;
    for (size_t i = 0; i < count; i++) {
        free(exec_argv[i]);
    }
    free(exec_argv);
}

static inline char** el_std_os_build_argv(
    const char* cmd_cstr,
    void* arg_ptrs,
    void* arg_lens,
    int64_t arg_count,
    uint64_t* meta
) {
    size_t n = arg_count > 0 ? (size_t)arg_count : 0;
    char** exec_argv = (char**)calloc(n + 2, sizeof(char*));
    if (!exec_argv) {
        fprintf(stderr, "elephant panic: out of memory\n");
        exit(1);
    }
    size_t cmd_len = strlen(cmd_cstr);
    exec_argv[0] = (char*)malloc(cmd_len + 1);
    if (!exec_argv[0]) {
        free(exec_argv);
        fprintf(stderr, "elephant panic: out of memory\n");
        exit(1);
    }
    memcpy(exec_argv[0], cmd_cstr, cmd_len + 1);
    const void* const* ptrs = (const void* const*)arg_ptrs;
    const int64_t* lens = (const int64_t*)arg_lens;
    for (size_t i = 0; i < n; i++) {
        int64_t alen = lens[i];
        const void* aptr = ptrs[i];
        if (alen < 0 || (alen > 0 && (!aptr || memchr(aptr, '\0', (size_t)alen) != NULL))) {
            el_std_os_free_argv(exec_argv, i + 1);
            el_std_os_set_err(meta, "argument contains null byte");
            return NULL;
        }
        size_t ulen = (size_t)alen;
        char* s = (char*)malloc(ulen + 1);
        if (!s) {
            el_std_os_free_argv(exec_argv, i + 1);
            fprintf(stderr, "elephant panic: out of memory\n");
            exit(1);
        }
        if (ulen > 0) memcpy(s, aptr, ulen);
        s[ulen] = '\0';
        exec_argv[i + 1] = s;
    }
    exec_argv[n + 1] = NULL;
    return exec_argv;
}

static inline bool el_std_os_exec(
    void* cmd_ptr,
    int64_t cmd_len,
    void* arg_ptrs,
    void* arg_lens,
    int64_t arg_count,
    void* out_meta
) {
    uint64_t* meta = (uint64_t*)out_meta;
    char sbuf[512];
    char* c = el_std_os_to_cstr(cmd_ptr, cmd_len, sbuf, sizeof(sbuf));
    if (!c) {
        el_std_os_set_err(meta, "path contains null byte");
        return false;
    }
    char** exec_argv = el_std_os_build_argv(c, arg_ptrs, arg_lens, arg_count, meta);
    if (c != sbuf) free(c);
    if (!exec_argv) {
        return false;
    }
    size_t n = arg_count > 0 ? (size_t)arg_count : 0;
    pid_t pid = fork();
    if (pid < 0) {
        int err = errno;
        el_std_os_free_argv(exec_argv, n + 1);
        el_std_os_set_err(meta, strerror(err));
        return false;
    }
    if (pid == 0) {
        execvp(exec_argv[0], exec_argv);
        _exit(127);
    }
    el_std_os_free_argv(exec_argv, n + 1);
    int status = 0;
    if (waitpid(pid, &status, 0) < 0) {
        el_std_os_set_err(meta, strerror(errno));
        return false;
    }
    if (WIFEXITED(status)) {
        meta[0] = (uint64_t)(int64_t)WEXITSTATUS(status);
        return true;
    }
    if (WIFSIGNALED(status)) {
        meta[0] = (uint64_t)(int64_t)(128 + WTERMSIG(status));
        return true;
    }
    el_std_os_set_err(meta, "process terminated abnormally");
    return false;
}

typedef struct {
    char* data;
    size_t len;
    size_t cap;
} ElStdOsBuf;

static inline void el_std_os_buf_push(ElStdOsBuf* b, const char* chunk, size_t n) {
    if (n == 0) return;
    if (b->len + n + 1 > b->cap) {
        size_t next_cap = b->cap == 0 ? 4096 : b->cap * 2;
        while (next_cap < b->len + n + 1) next_cap *= 2;
        char* nb = (char*)realloc(b->data, next_cap);
        if (!nb) {
            fprintf(stderr, "elephant panic: out of memory\n");
            exit(1);
        }
        b->data = nb;
        b->cap = next_cap;
    }
    memcpy(b->data + b->len, chunk, n);
    b->len += n;
    b->data[b->len] = '\0';
}

static inline void el_std_os_drain_fd(int fd, ElStdOsBuf* out, bool* open_flag) {
    char tmp[4096];
    for (;;) {
        ssize_t n = read(fd, tmp, sizeof(tmp));
        if (n > 0) {
            el_std_os_buf_push(out, tmp, (size_t)n);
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

static inline bool el_std_os_exec_capture(
    void* cmd_ptr,
    int64_t cmd_len,
    void* arg_ptrs,
    void* arg_lens,
    int64_t arg_count,
    void* out_meta
) {
    uint64_t* meta = (uint64_t*)out_meta;
    char sbuf[512];
    char* c = el_std_os_to_cstr(cmd_ptr, cmd_len, sbuf, sizeof(sbuf));
    if (!c) {
        el_std_os_set_err(meta, "path contains null byte");
        return false;
    }
    char** exec_argv = el_std_os_build_argv(c, arg_ptrs, arg_lens, arg_count, meta);
    if (c != sbuf) free(c);
    if (!exec_argv) {
        return false;
    }
    size_t n = arg_count > 0 ? (size_t)arg_count : 0;

    int out_pipe[2] = { -1, -1 };
    int err_pipe[2] = { -1, -1 };
    int exec_pipe[2] = { -1, -1 };
    if (pipe(out_pipe) != 0 || pipe(err_pipe) != 0 || pipe(exec_pipe) != 0) {
        int err = errno;
        if (out_pipe[0] >= 0) { close(out_pipe[0]); close(out_pipe[1]); }
        if (err_pipe[0] >= 0) { close(err_pipe[0]); close(err_pipe[1]); }
        if (exec_pipe[0] >= 0) { close(exec_pipe[0]); close(exec_pipe[1]); }
        el_std_os_free_argv(exec_argv, n + 1);
        el_std_os_set_err(meta, strerror(err));
        return false;
    }
    fcntl(exec_pipe[1], F_SETFD, FD_CLOEXEC);

    pid_t pid = fork();
    if (pid < 0) {
        int err = errno;
        close(out_pipe[0]); close(out_pipe[1]);
        close(err_pipe[0]); close(err_pipe[1]);
        close(exec_pipe[0]); close(exec_pipe[1]);
        el_std_os_free_argv(exec_argv, n + 1);
        el_std_os_set_err(meta, strerror(err));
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
        execvp(exec_argv[0], exec_argv);
        int child_err = errno;
        ssize_t ignored = write(exec_pipe[1], &child_err, sizeof(child_err));
        (void)ignored;
        close(exec_pipe[1]);
        _exit(127);
    }

    close(out_pipe[1]);
    close(err_pipe[1]);
    close(exec_pipe[1]);
    el_std_os_free_argv(exec_argv, n + 1);

    int exec_errno = 0;
    ssize_t en = read(exec_pipe[0], &exec_errno, sizeof(exec_errno));
    close(exec_pipe[0]);
    if (en == (ssize_t)sizeof(exec_errno)) {
        close(out_pipe[0]);
        close(err_pipe[0]);
        int st = 0;
        waitpid(pid, &st, 0);
        el_std_os_set_err(meta, strerror(exec_errno));
        return false;
    }

    fcntl(out_pipe[0], F_SETFL, O_NONBLOCK);
    fcntl(err_pipe[0], F_SETFL, O_NONBLOCK);
    ElStdOsBuf ob = { NULL, 0, 0 };
    ElStdOsBuf eb = { NULL, 0, 0 };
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
            el_std_os_drain_fd(out_pipe[0], &ob, &out_open);
        }
        if (err_slot >= 0 && (fds[err_slot].revents & (POLLIN | POLLHUP | POLLERR))) {
            el_std_os_drain_fd(err_pipe[0], &eb, &err_open);
        }
    }
    close(out_pipe[0]);
    close(err_pipe[0]);

    int status = 0;
    if (waitpid(pid, &status, 0) < 0) {
        free(ob.data);
        free(eb.data);
        el_std_os_set_err(meta, strerror(errno));
        return false;
    }
    int64_t code = 0;
    if (WIFEXITED(status)) {
        code = (int64_t)WEXITSTATUS(status);
    } else if (WIFSIGNALED(status)) {
        code = (int64_t)(128 + WTERMSIG(status));
    } else {
        free(ob.data);
        free(eb.data);
        el_std_os_set_err(meta, "process terminated abnormally");
        return false;
    }
    meta[0] = (uint64_t)code;
    meta[1] = (uint64_t)(uintptr_t)ob.data;
    meta[2] = (uint64_t)ob.len;
    meta[3] = (uint64_t)(uintptr_t)eb.data;
    meta[4] = (uint64_t)eb.len;
    return true;
}

static inline bool el_std_os_env_get(void* p, int64_t plen, void* out_meta) {
    uint64_t* meta = (uint64_t*)out_meta;
    char sbuf[256];
    char* cp = el_std_os_to_cstr(p, plen, sbuf, sizeof(sbuf));
    if (!cp) return false;
    const char* val = getenv(cp);
    if (cp != sbuf) free(cp);
    if (!val) return false;
    int64_t vlen = 0;
    char* vbuf = el_std_os_dup_cstr(val, &vlen);
    meta[0] = (uint64_t)(uintptr_t)vbuf;
    meta[1] = (uint64_t)vlen;
    return true;
}

static inline bool el_std_os_env_set(void* p1, int64_t l1, void* p2, int64_t l2, void* out_meta) {
    uint64_t* meta = (uint64_t*)out_meta;
    char s1[256];
    char s2[512];
    char* k = el_std_os_to_cstr(p1, l1, s1, sizeof(s1));
    if (!k) {
        el_std_os_set_err(meta, "env name contains null byte");
        return false;
    }
    char* v = el_std_os_to_cstr(p2, l2, s2, sizeof(s2));
    if (!v) {
        if (k != s1) free(k);
        el_std_os_set_err(meta, "env value contains null byte");
        return false;
    }
    bool ok = setenv(k, v, 1) == 0;
    if (!ok) el_std_os_set_err(meta, strerror(errno));
    if (k != s1) free(k);
    if (v != s2) free(v);
    return ok;
}

static inline bool el_std_os_env_remove(void* p, int64_t plen, void* out_meta) {
    uint64_t* meta = (uint64_t*)out_meta;
    char sbuf[256];
    char* k = el_std_os_to_cstr(p, plen, sbuf, sizeof(sbuf));
    if (!k) {
        el_std_os_set_err(meta, "env name contains null byte");
        return false;
    }
    bool ok = unsetenv(k) == 0;
    if (!ok) el_std_os_set_err(meta, strerror(errno));
    if (k != sbuf) free(k);
    return ok;
}

static inline bool el_std_os_cwd(void* out_meta) {
    uint64_t* meta = (uint64_t*)out_meta;
    size_t cap = 512;
    char* buf = (char*)malloc(cap);
    if (!buf) {
        fprintf(stderr, "elephant panic: out of memory\n");
        exit(1);
    }
    while (!getcwd(buf, cap)) {
        if (errno != ERANGE) {
            int err = errno;
            free(buf);
            el_std_os_set_err(meta, strerror(err));
            return false;
        }
        cap *= 2;
        char* nb = (char*)realloc(buf, cap);
        if (!nb) {
            free(buf);
            fprintf(stderr, "elephant panic: out of memory\n");
            exit(1);
        }
        buf = nb;
    }
    meta[0] = (uint64_t)(uintptr_t)buf;
    meta[1] = (uint64_t)strlen(buf);
    return true;
}

static inline bool el_std_os_set_cwd(void* p, int64_t plen, void* out_meta) {
    uint64_t* meta = (uint64_t*)out_meta;
    char sbuf[512];
    char* cp = el_std_os_to_cstr(p, plen, sbuf, sizeof(sbuf));
    if (!cp) {
        el_std_os_set_err(meta, "path contains null byte");
        return false;
    }
    bool ok = chdir(cp) == 0;
    if (!ok) el_std_os_set_err(meta, strerror(errno));
    if (cp != sbuf) free(cp);
    return ok;
}

static inline const char* el_std_os_temp_dir(void) {
    const char* td = getenv("TMPDIR");
    if (!td || !*td) return "/tmp";
    return td;
}

static inline int64_t el_std_os_pid(void) {
    return (int64_t)getpid();
}

static inline void el_std_os_exit(int64_t code) {
    exit((int)code);
}

extern char** environ;

static inline int64_t el_std_os_env_count(void) {
    if (!environ) return 0;
    int64_t n = 0;
    while (environ[n] != NULL) {
        n++;
    }
    return n;
}

static inline const char* el_std_os_env_at(int64_t idx) {
    if (!environ || idx < 0) return NULL;
    return environ[idx];
}

#endif
