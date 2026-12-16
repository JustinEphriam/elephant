#ifndef EL_STD_FS_RT_H
#define EL_STD_FS_RT_H

#include <dirent.h>
#include <errno.h>
#include <fcntl.h>
#include <limits.h>
#include <stdbool.h>
#include <stdint.h>
#include <stdio.h>
#include <stdlib.h>
#include <string.h>
#include <sys/stat.h>
#include <unistd.h>

struct ElStdFsDir {
    DIR* d;
    char* path;
    size_t path_len;
};

static inline void el_std_fs_free(void* p) {
    free(p);
}

static inline void el_std_fs_memcpy(void* dst, void* src, int64_t n) {
    if (dst && src && n > 0) {
        memcpy(dst, src, (size_t)n);
    }
}

static inline char* el_std_fs_dup_cstr(const char* s, int64_t* out_len) {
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

static inline void el_std_fs_set_err(uint64_t* meta, const char* msg) {
    int64_t elen = 0;
    char* ebuf = el_std_fs_dup_cstr(msg, &elen);
    meta[0] = (uint64_t)(uintptr_t)ebuf;
    meta[1] = (uint64_t)elen;
}

static inline char* el_std_fs_to_cpath(const void* ptr, int64_t len, char* stack_buf, size_t stack_cap) {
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

static inline bool el_std_fs_exists(void* p, int64_t plen) {
    char sbuf[512];
    char* cp = el_std_fs_to_cpath(p, plen, sbuf, sizeof(sbuf));
    if (!cp) return false;
    bool ok = access(cp, F_OK) == 0;
    if (cp != sbuf) free(cp);
    return ok;
}

static inline bool el_std_fs_is_dir(void* p, int64_t plen) {
    char sbuf[512];
    char* cp = el_std_fs_to_cpath(p, plen, sbuf, sizeof(sbuf));
    if (!cp) return false;
    struct stat st;
    bool ok = stat(cp, &st) == 0 && S_ISDIR(st.st_mode);
    if (cp != sbuf) free(cp);
    return ok;
}

static inline bool el_std_fs_is_file(void* p, int64_t plen) {
    char sbuf[512];
    char* cp = el_std_fs_to_cpath(p, plen, sbuf, sizeof(sbuf));
    if (!cp) return false;
    struct stat st;
    bool ok = stat(cp, &st) == 0 && S_ISREG(st.st_mode);
    if (cp != sbuf) free(cp);
    return ok;
}

static inline bool el_std_fs_is_real_dir(void* p, int64_t plen) {
    char sbuf[512];
    char* cp = el_std_fs_to_cpath(p, plen, sbuf, sizeof(sbuf));
    if (!cp) return false;
    struct stat st;
    bool ok = lstat(cp, &st) == 0 && S_ISDIR(st.st_mode);
    if (cp != sbuf) free(cp);
    return ok;
}

static inline bool el_std_fs_file_size(void* p, int64_t plen, void* out_meta) {
    uint64_t* meta = (uint64_t*)out_meta;
    char sbuf[512];
    char* cp = el_std_fs_to_cpath(p, plen, sbuf, sizeof(sbuf));
    if (!cp) {
        el_std_fs_set_err(meta, "path contains null byte");
        return false;
    }
    struct stat st;
    if (stat(cp, &st) != 0) {
        int err = errno;
        if (cp != sbuf) free(cp);
        el_std_fs_set_err(meta, strerror(err));
        return false;
    }
    if (cp != sbuf) free(cp);
    meta[0] = (uint64_t)st.st_size;
    return true;
}

static inline bool el_std_fs_read_file(void* p, int64_t plen, void* out_meta) {
    uint64_t* meta = (uint64_t*)out_meta;
    char sbuf[512];
    char* cp = el_std_fs_to_cpath(p, plen, sbuf, sizeof(sbuf));
    if (!cp) {
        el_std_fs_set_err(meta, "path contains null byte");
        return false;
    }
    int fd = open(cp, O_RDONLY);
    if (cp != sbuf) free(cp);
    if (fd < 0) {
        el_std_fs_set_err(meta, strerror(errno));
        return false;
    }
    struct stat st;
    size_t cap = 4096;
    if (fstat(fd, &st) == 0 && st.st_size > 0) {
        cap = (size_t)st.st_size + 1;
    }
    char* buf = (char*)malloc(cap);
    if (!buf) {
        close(fd);
        fprintf(stderr, "elephant panic: out of memory\n");
        exit(1);
    }
    size_t total = 0;
    for (;;) {
        if (total + 1 >= cap) {
            cap *= 2;
            char* nb = (char*)realloc(buf, cap);
            if (!nb) {
                free(buf);
                close(fd);
                fprintf(stderr, "elephant panic: out of memory\n");
                exit(1);
            }
            buf = nb;
        }
        ssize_t n = read(fd, buf + total, cap - 1 - total);
        if (n < 0) {
            if (errno == EINTR) continue;
            int err = errno;
            free(buf);
            close(fd);
            el_std_fs_set_err(meta, strerror(err));
            return false;
        }
        if (n == 0) break;
        total += (size_t)n;
    }
    close(fd);
    buf[total] = '\0';
    meta[0] = (uint64_t)(uintptr_t)buf;
    meta[1] = (uint64_t)total;
    return true;
}

static inline bool el_std_fs_write_file(void* p, int64_t plen, void* c, int64_t clen, void* out_meta) {
    uint64_t* meta = (uint64_t*)out_meta;
    char sbuf[512];
    char* cp = el_std_fs_to_cpath(p, plen, sbuf, sizeof(sbuf));
    if (!cp) {
        el_std_fs_set_err(meta, "path contains null byte");
        return false;
    }
    FILE* f = fopen(cp, "wb");
    if (cp != sbuf) free(cp);
    if (!f) {
        el_std_fs_set_err(meta, strerror(errno));
        return false;
    }
    if (c && clen > 0) {
        size_t written = fwrite(c, 1, (size_t)clen, f);
        if (written != (size_t)clen) {
            fclose(f);
            el_std_fs_set_err(meta, "write error");
            return false;
        }
    }
    if (fclose(f) != 0) {
        el_std_fs_set_err(meta, strerror(errno));
        return false;
    }
    return true;
}

static inline bool el_std_fs_append_file(void* p, int64_t plen, void* c, int64_t clen, void* out_meta) {
    uint64_t* meta = (uint64_t*)out_meta;
    char sbuf[512];
    char* cp = el_std_fs_to_cpath(p, plen, sbuf, sizeof(sbuf));
    if (!cp) {
        el_std_fs_set_err(meta, "path contains null byte");
        return false;
    }
    int fd = open(cp, O_WRONLY | O_CREAT | O_APPEND, 0644);
    if (cp != sbuf) free(cp);
    if (fd < 0) {
        el_std_fs_set_err(meta, strerror(errno));
        return false;
    }
    size_t written = 0;
    size_t total = clen > 0 ? (size_t)clen : 0;
    const char* bytes = (const char*)c;
    while (written < total) {
        ssize_t n = write(fd, bytes + written, total - written);
        if (n < 0) {
            if (errno == EINTR) continue;
            int err = errno;
            close(fd);
            el_std_fs_set_err(meta, strerror(err));
            return false;
        }
        written += (size_t)n;
    }
    if (close(fd) != 0) {
        el_std_fs_set_err(meta, strerror(errno));
        return false;
    }
    return true;
}

static inline bool el_std_fs_mkdir(void* p, int64_t plen, void* out_meta) {
    uint64_t* meta = (uint64_t*)out_meta;
    char sbuf[512];
    char* cp = el_std_fs_to_cpath(p, plen, sbuf, sizeof(sbuf));
    if (!cp) {
        el_std_fs_set_err(meta, "path contains null byte");
        return false;
    }
    bool ok = mkdir(cp, 0755) == 0;
    if (!ok) el_std_fs_set_err(meta, strerror(errno));
    if (cp != sbuf) free(cp);
    return ok;
}

static inline bool el_std_fs_mkdir_all(void* p, int64_t plen, void* out_meta) {
    uint64_t* meta = (uint64_t*)out_meta;
    if (plen <= 0) return true;
    char sbuf[512];
    char* cp = el_std_fs_to_cpath(p, plen, sbuf, sizeof(sbuf));
    if (!cp) {
        el_std_fs_set_err(meta, "path contains null byte");
        return false;
    }
    size_t slen = strlen(cp);
    char* mut_p = (char*)malloc(slen + 1);
    if (!mut_p) {
        if (cp != sbuf) free(cp);
        fprintf(stderr, "elephant panic: out of memory\n");
        exit(1);
    }
    memcpy(mut_p, cp, slen + 1);
    if (cp != sbuf) free(cp);
    for (size_t i = 1; i <= slen; i++) {
        if (mut_p[i] == '/' || mut_p[i] == '\0') {
            char saved = mut_p[i];
            mut_p[i] = '\0';
            if (strcmp(mut_p, "/") != 0 && strcmp(mut_p, ".") != 0) {
                if (mkdir(mut_p, 0755) != 0) {
                    if (errno == EEXIST) {
                        struct stat st;
                        if (stat(mut_p, &st) != 0 || !S_ISDIR(st.st_mode)) {
                            el_std_fs_set_err(meta, strerror(ENOTDIR));
                            free(mut_p);
                            return false;
                        }
                    } else {
                        el_std_fs_set_err(meta, strerror(errno));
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

static inline bool el_std_fs_remove(void* p, int64_t plen, void* out_meta) {
    uint64_t* meta = (uint64_t*)out_meta;
    char sbuf[512];
    char* cp = el_std_fs_to_cpath(p, plen, sbuf, sizeof(sbuf));
    if (!cp) {
        el_std_fs_set_err(meta, "path contains null byte");
        return false;
    }
    bool ok = unlink(cp) == 0;
    if (!ok && (errno == EISDIR || errno == EPERM)) {
        ok = rmdir(cp) == 0;
    }
    if (!ok) el_std_fs_set_err(meta, strerror(errno));
    if (cp != sbuf) free(cp);
    return ok;
}

static inline bool el_std_fs_remove_all_cstr(const char* cp, uint64_t* meta) {
    struct stat st;
    if (lstat(cp, &st) != 0) {
        el_std_fs_set_err(meta, strerror(errno));
        return false;
    }
    if (!S_ISDIR(st.st_mode)) {
        if (unlink(cp) != 0) {
            el_std_fs_set_err(meta, strerror(errno));
            return false;
        }
        return true;
    }
    DIR* d = opendir(cp);
    if (!d) {
        el_std_fs_set_err(meta, strerror(errno));
        return false;
    }
    size_t plen = strlen(cp);
    struct dirent* ent;
    while ((ent = readdir(d)) != NULL) {
        if (strcmp(ent->d_name, ".") == 0 || strcmp(ent->d_name, "..") == 0) continue;
        size_t nlen = strlen(ent->d_name);
        char* child = (char*)malloc(plen + 1 + nlen + 1);
        if (!child) {
            closedir(d);
            fprintf(stderr, "elephant panic: out of memory\n");
            exit(1);
        }
        memcpy(child, cp, plen);
        size_t pos = plen;
        if (pos == 0 || child[pos - 1] != '/') child[pos++] = '/';
        memcpy(child + pos, ent->d_name, nlen + 1);
        bool ok = el_std_fs_remove_all_cstr(child, meta);
        free(child);
        if (!ok) {
            closedir(d);
            return false;
        }
    }
    closedir(d);
    if (rmdir(cp) != 0) {
        el_std_fs_set_err(meta, strerror(errno));
        return false;
    }
    return true;
}

static inline bool el_std_fs_remove_all(void* p, int64_t plen, void* out_meta) {
    uint64_t* meta = (uint64_t*)out_meta;
    char sbuf[512];
    char* cp = el_std_fs_to_cpath(p, plen, sbuf, sizeof(sbuf));
    if (!cp) {
        el_std_fs_set_err(meta, "path contains null byte");
        return false;
    }
    bool ok = el_std_fs_remove_all_cstr(cp, meta);
    if (cp != sbuf) free(cp);
    return ok;
}

static inline bool el_std_fs_rename(void* p1, int64_t l1, void* p2, int64_t l2, void* out_meta) {
    uint64_t* meta = (uint64_t*)out_meta;
    char s1[512];
    char s2[512];
    char* cp1 = el_std_fs_to_cpath(p1, l1, s1, sizeof(s1));
    if (!cp1) {
        el_std_fs_set_err(meta, "path contains null byte");
        return false;
    }
    char* cp2 = el_std_fs_to_cpath(p2, l2, s2, sizeof(s2));
    if (!cp2) {
        if (cp1 != s1) free(cp1);
        el_std_fs_set_err(meta, "path contains null byte");
        return false;
    }
    bool ok = rename(cp1, cp2) == 0;
    if (!ok) el_std_fs_set_err(meta, strerror(errno));
    if (cp1 != s1) free(cp1);
    if (cp2 != s2) free(cp2);
    return ok;
}

static inline bool el_std_fs_canonicalize(void* p, int64_t plen, void* out_meta) {
    uint64_t* meta = (uint64_t*)out_meta;
    char sbuf[512];
    char* cp = el_std_fs_to_cpath(p, plen, sbuf, sizeof(sbuf));
    if (!cp) {
        el_std_fs_set_err(meta, "path contains null byte");
        return false;
    }
    char* rp = realpath(cp, NULL);
    if (cp != sbuf) free(cp);
    if (!rp) {
        el_std_fs_set_err(meta, strerror(errno));
        return false;
    }
    meta[0] = (uint64_t)(uintptr_t)rp;
    meta[1] = (uint64_t)strlen(rp);
    return true;
}

static inline bool el_std_fs_copy(void* p1, int64_t l1, void* p2, int64_t l2, void* out_meta) {
    uint64_t* meta = (uint64_t*)out_meta;
    char s1[512];
    char s2[512];
    char* cp1 = el_std_fs_to_cpath(p1, l1, s1, sizeof(s1));
    if (!cp1) {
        el_std_fs_set_err(meta, "path contains null byte");
        return false;
    }
    char* cp2 = el_std_fs_to_cpath(p2, l2, s2, sizeof(s2));
    if (!cp2) {
        if (cp1 != s1) free(cp1);
        el_std_fs_set_err(meta, "path contains null byte");
        return false;
    }
    int in_fd = open(cp1, O_RDONLY);
    int in_err = errno;
    if (cp1 != s1) free(cp1);
    if (in_fd < 0) {
        if (cp2 != s2) free(cp2);
        el_std_fs_set_err(meta, strerror(in_err));
        return false;
    }
    struct stat st;
    mode_t mode = 0644;
    if (fstat(in_fd, &st) == 0) {
        mode = st.st_mode & 0777;
    }
    int out_fd = open(cp2, O_WRONLY | O_CREAT | O_TRUNC, mode);
    int out_err = errno;
    if (cp2 != s2) free(cp2);
    if (out_fd < 0) {
        close(in_fd);
        el_std_fs_set_err(meta, strerror(out_err));
        return false;
    }
    char buf[16384];
    for (;;) {
        ssize_t nr = read(in_fd, buf, sizeof(buf));
        if (nr < 0) {
            if (errno == EINTR) continue;
            el_std_fs_set_err(meta, strerror(errno));
            close(in_fd);
            close(out_fd);
            return false;
        }
        if (nr == 0) break;
        size_t off = 0;
        while (off < (size_t)nr) {
            ssize_t nw = write(out_fd, buf + off, (size_t)nr - off);
            if (nw < 0) {
                if (errno == EINTR) continue;
                el_std_fs_set_err(meta, strerror(errno));
                close(in_fd);
                close(out_fd);
                return false;
            }
            off += (size_t)nw;
        }
    }
    close(in_fd);
    if (close(out_fd) != 0) {
        el_std_fs_set_err(meta, strerror(errno));
        return false;
    }
    return true;
}

static inline struct ElStdFsDir* el_std_fs_dir_open(void* p, int64_t plen, void* out_meta) {
    uint64_t* meta = (uint64_t*)out_meta;
    char sbuf[512];
    char* cp = el_std_fs_to_cpath(p, plen, sbuf, sizeof(sbuf));
    if (!cp) {
        el_std_fs_set_err(meta, "path contains null byte");
        return NULL;
    }
    DIR* d = opendir(cp);
    if (!d) {
        int err = errno;
        if (cp != sbuf) free(cp);
        el_std_fs_set_err(meta, strerror(err));
        return NULL;
    }
    size_t dlen = strlen(cp);
    char* pcopy = (char*)malloc(dlen + 1);
    if (!pcopy) {
        closedir(d);
        if (cp != sbuf) free(cp);
        fprintf(stderr, "elephant panic: out of memory\n");
        exit(1);
    }
    memcpy(pcopy, cp, dlen + 1);
    if (cp != sbuf) free(cp);
    struct ElStdFsDir* it = (struct ElStdFsDir*)malloc(sizeof(struct ElStdFsDir));
    if (!it) {
        closedir(d);
        free(pcopy);
        fprintf(stderr, "elephant panic: out of memory\n");
        exit(1);
    }
    it->d = d;
    it->path = pcopy;
    it->path_len = dlen;
    return it;
}

static inline bool el_std_fs_dirent_is_dir(const char* dir_path, size_t dir_len, const struct dirent* ent) {
#ifdef DT_DIR
    if (ent->d_type == DT_DIR) return true;
    if (ent->d_type != DT_UNKNOWN) return false;
#endif
    size_t nlen = strlen(ent->d_name);
    bool need_slash = dir_len > 0 && dir_path[dir_len - 1] != '/';
    size_t total = dir_len + (need_slash ? 1 : 0) + nlen + 1;
    char* full = (char*)malloc(total);
    if (!full) {
        fprintf(stderr, "elephant panic: out of memory\n");
        exit(1);
    }
    if (dir_len > 0) memcpy(full, dir_path, dir_len);
    size_t pos = dir_len;
    if (need_slash) full[pos++] = '/';
    memcpy(full + pos, ent->d_name, nlen + 1);
    struct stat st;
    bool is_d = lstat(full, &st) == 0 && S_ISDIR(st.st_mode);
    free(full);
    return is_d;
}

static inline int64_t el_std_fs_dir_next(struct ElStdFsDir* it, void* out_meta) {
    uint64_t* meta = (uint64_t*)out_meta;
    struct dirent* ent;
    while ((ent = readdir(it->d)) != NULL) {
        if (strcmp(ent->d_name, ".") == 0 || strcmp(ent->d_name, "..") == 0) continue;
        meta[0] = (uint64_t)(uintptr_t)ent->d_name;
        meta[1] = (uint64_t)strlen(ent->d_name);
        return el_std_fs_dirent_is_dir(it->path, it->path_len, ent) ? 2 : 1;
    }
    return 0;
}

static inline void el_std_fs_dir_close(struct ElStdFsDir* it) {
    if (!it) return;
    closedir(it->d);
    free(it->path);
    free(it);
}

static inline bool el_std_fs_file_open(void* p, int64_t plen, int64_t mode, void* out_meta) {
    uint64_t* meta = (uint64_t*)out_meta;
    char sbuf[512];
    char* cp = el_std_fs_to_cpath(p, plen, sbuf, sizeof(sbuf));
    if (!cp) {
        el_std_fs_set_err(meta, "path contains null byte");
        return false;
    }
    int fd = -1;
    if (mode == 0) {
        fd = open(cp, O_RDONLY);
    } else if (mode == 1) {
        fd = open(cp, O_WRONLY | O_CREAT | O_TRUNC, 0644);
    } else {
        fd = open(cp, O_WRONLY | O_CREAT | O_APPEND, 0644);
    }
    int err = errno;
    if (cp != sbuf) free(cp);
    if (fd < 0) {
        el_std_fs_set_err(meta, strerror(err));
        return false;
    }
    meta[0] = (uint64_t)(int64_t)fd;
    return true;
}

static inline bool el_std_fs_file_read(int64_t fd, void* buf, int64_t cap, void* out_meta) {
    uint64_t* meta = (uint64_t*)out_meta;
    if (cap <= 0 || !buf) {
        meta[0] = 0;
        return true;
    }
    for (;;) {
        ssize_t n = read((int)fd, buf, (size_t)cap);
        if (n >= 0) {
            meta[0] = (uint64_t)n;
            return true;
        }
        if (errno == EINTR) continue;
        el_std_fs_set_err(meta, strerror(errno));
        return false;
    }
}

static inline bool el_std_fs_file_write(int64_t fd, void* buf, int64_t len, void* out_meta) {
    uint64_t* meta = (uint64_t*)out_meta;
    if (len <= 0 || !buf) {
        meta[0] = 0;
        return true;
    }
    for (;;) {
        ssize_t n = write((int)fd, buf, (size_t)len);
        if (n >= 0) {
            meta[0] = (uint64_t)n;
            return true;
        }
        if (errno == EINTR) continue;
        el_std_fs_set_err(meta, strerror(errno));
        return false;
    }
}

static inline bool el_std_fs_file_seek(int64_t fd, int64_t offset, int64_t whence_id, void* out_meta) {
    uint64_t* meta = (uint64_t*)out_meta;
    int whence = SEEK_SET;
    if (whence_id == 0) {
        whence = SEEK_SET;
    } else if (whence_id == 1) {
        whence = SEEK_CUR;
    } else if (whence_id == 2) {
        whence = SEEK_END;
    } else {
        el_std_fs_set_err(meta, "invalid seek whence");
        return false;
    }
    off_t pos = lseek((int)fd, (off_t)offset, whence);
    if (pos < 0) {
        el_std_fs_set_err(meta, strerror(errno));
        return false;
    }
    meta[0] = (uint64_t)(int64_t)pos;
    return true;
}

static inline bool el_std_fs_file_sync(int64_t fd, void* out_meta) {
    uint64_t* meta = (uint64_t*)out_meta;
    if (fsync((int)fd) != 0) {
        el_std_fs_set_err(meta, strerror(errno));
        return false;
    }
    return true;
}

static inline void el_std_fs_file_close(int64_t fd) {
    if (fd >= 0) {
        close((int)fd);
    }
}

static inline bool el_std_fs_symlink(void* p1, int64_t l1, void* p2, int64_t l2, void* out_meta) {
    uint64_t* meta = (uint64_t*)out_meta;
    char s1[512];
    char s2[512];
    char* cp1 = el_std_fs_to_cpath(p1, l1, s1, sizeof(s1));
    if (!cp1) {
        el_std_fs_set_err(meta, "path contains null byte");
        return false;
    }
    char* cp2 = el_std_fs_to_cpath(p2, l2, s2, sizeof(s2));
    if (!cp2) {
        if (cp1 != s1) free(cp1);
        el_std_fs_set_err(meta, "path contains null byte");
        return false;
    }
    bool ok = symlink(cp1, cp2) == 0;
    if (!ok) el_std_fs_set_err(meta, strerror(errno));
    if (cp1 != s1) free(cp1);
    if (cp2 != s2) free(cp2);
    return ok;
}

static inline bool el_std_fs_read_link(void* p, int64_t plen, void* out_meta) {
    uint64_t* meta = (uint64_t*)out_meta;
    char sbuf[512];
    char* cp = el_std_fs_to_cpath(p, plen, sbuf, sizeof(sbuf));
    if (!cp) {
        el_std_fs_set_err(meta, "path contains null byte");
        return false;
    }
    size_t cap = 512;
    char* buf = (char*)malloc(cap);
    if (!buf) {
        if (cp != sbuf) free(cp);
        fprintf(stderr, "elephant panic: out of memory\n");
        exit(1);
    }
    for (;;) {
        ssize_t n = readlink(cp, buf, cap);
        if (n < 0) {
            int err = errno;
            free(buf);
            if (cp != sbuf) free(cp);
            el_std_fs_set_err(meta, strerror(err));
            return false;
        }
        if ((size_t)n < cap) {
            buf[n] = '\0';
            if (cp != sbuf) free(cp);
            meta[0] = (uint64_t)(uintptr_t)buf;
            meta[1] = (uint64_t)n;
            return true;
        }
        cap *= 2;
        char* nb = (char*)realloc(buf, cap);
        if (!nb) {
            free(buf);
            if (cp != sbuf) free(cp);
            fprintf(stderr, "elephant panic: out of memory\n");
            exit(1);
        }
        buf = nb;
    }
}

static inline bool el_std_fs_is_symlink(void* p, int64_t plen) {
    char sbuf[512];
    char* cp = el_std_fs_to_cpath(p, plen, sbuf, sizeof(sbuf));
    if (!cp) return false;
    struct stat st;
    bool ok = lstat(cp, &st) == 0 && S_ISLNK(st.st_mode);
    if (cp != sbuf) free(cp);
    return ok;
}

#endif
