#ifndef EL_STD_NET_RT_H
#define EL_STD_NET_RT_H

#include <arpa/inet.h>
#include <errno.h>
#include <netdb.h>
#include <netinet/in.h>
#include <stdbool.h>
#include <stdint.h>
#include <stdio.h>
#include <stdlib.h>
#include <string.h>
#include <sys/socket.h>
#include <sys/time.h>
#include <sys/types.h>
#include <unistd.h>

static inline void el_std_net_free(void* p) {
    free(p);
}

static inline void el_std_net_set_err(uint64_t* meta, const char* msg) {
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
}

static inline char* el_std_net_to_cstr(const void* ptr, int64_t len, char* stack_buf, size_t stack_cap) {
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

static inline bool el_std_net_resolve(
    void* host_ptr,
    int64_t host_len,
    int64_t port,
    int socktype,
    int flags,
    struct addrinfo** out_res,
    uint64_t* meta
) {
    if (port < 0 || port > 65535) {
        el_std_net_set_err(meta, "port out of range (0..65535)");
        return false;
    }
    char hbuf[256];
    char* h = el_std_net_to_cstr(host_ptr, host_len, hbuf, sizeof(hbuf));
    if (!h) {
        el_std_net_set_err(meta, "host contains null byte");
        return false;
    }
    char pbuf[16];
    snprintf(pbuf, sizeof(pbuf), "%lld", (long long)port);
    struct addrinfo hints;
    memset(&hints, 0, sizeof(hints));
    hints.ai_family = AF_UNSPEC;
    hints.ai_socktype = socktype;
    hints.ai_flags = flags;
    const char* node = (h[0] == '\0') ? NULL : h;
    int rc = getaddrinfo(node, pbuf, &hints, out_res);
    if (h != hbuf) free(h);
    if (rc != 0) {
        el_std_net_set_err(meta, gai_strerror(rc));
        return false;
    }
    return true;
}

static inline bool el_std_net_tcp_listen(void* host_ptr, int64_t host_len, int64_t port, void* out_meta) {
    uint64_t* meta = (uint64_t*)out_meta;
    struct addrinfo* res = NULL;
    if (!el_std_net_resolve(host_ptr, host_len, port, SOCK_STREAM, AI_PASSIVE, &res, meta)) {
        return false;
    }
    int fd = -1;
    int last_err = EINVAL;
    for (struct addrinfo* p = res; p != NULL; p = p->ai_next) {
        int s = socket(p->ai_family, p->ai_socktype, p->ai_protocol);
        if (s < 0) {
            last_err = errno;
            continue;
        }
        int yes = 1;
        setsockopt(s, SOL_SOCKET, SO_REUSEADDR, &yes, sizeof(yes));
        if (bind(s, p->ai_addr, p->ai_addrlen) == 0 && listen(s, 128) == 0) {
            fd = s;
            break;
        }
        last_err = errno;
        close(s);
    }
    freeaddrinfo(res);
    if (fd < 0) {
        el_std_net_set_err(meta, strerror(last_err));
        return false;
    }
    meta[0] = (uint64_t)(int64_t)fd;
    return true;
}

static inline bool el_std_net_local_port(int64_t fd, void* out_meta) {
    uint64_t* meta = (uint64_t*)out_meta;
    struct sockaddr_storage ss;
    socklen_t slen = sizeof(ss);
    if (getsockname((int)fd, (struct sockaddr*)&ss, &slen) != 0) {
        el_std_net_set_err(meta, strerror(errno));
        return false;
    }
    uint16_t port = 0;
    if (ss.ss_family == AF_INET) {
        struct sockaddr_in* s4 = (struct sockaddr_in*)&ss;
        port = ntohs(s4->sin_port);
    } else if (ss.ss_family == AF_INET6) {
        struct sockaddr_in6* s6 = (struct sockaddr_in6*)&ss;
        port = ntohs(s6->sin6_port);
    } else {
        el_std_net_set_err(meta, "unsupported address family");
        return false;
    }
    meta[0] = (uint64_t)port;
    return true;
}

static inline bool el_std_net_tcp_accept(int64_t listener_fd, void* out_meta) {
    uint64_t* meta = (uint64_t*)out_meta;
    for (;;) {
        int client = accept((int)listener_fd, NULL, NULL);
        if (client >= 0) {
            meta[0] = (uint64_t)(int64_t)client;
            return true;
        }
        if (errno == EINTR) continue;
        el_std_net_set_err(meta, strerror(errno));
        return false;
    }
}

static inline bool el_std_net_tcp_connect(void* host_ptr, int64_t host_len, int64_t port, void* out_meta) {
    uint64_t* meta = (uint64_t*)out_meta;
    struct addrinfo* res = NULL;
    if (!el_std_net_resolve(host_ptr, host_len, port, SOCK_STREAM, 0, &res, meta)) {
        return false;
    }
    int fd = -1;
    int last_err = ECONNREFUSED;
    for (struct addrinfo* p = res; p != NULL; p = p->ai_next) {
        int s = socket(p->ai_family, p->ai_socktype, p->ai_protocol);
        if (s < 0) {
            last_err = errno;
            continue;
        }
        int rc;
        do {
            rc = connect(s, p->ai_addr, p->ai_addrlen);
        } while (rc != 0 && errno == EINTR);
        if (rc == 0) {
            fd = s;
            break;
        }
        last_err = errno;
        close(s);
    }
    freeaddrinfo(res);
    if (fd < 0) {
        el_std_net_set_err(meta, strerror(last_err));
        return false;
    }
    meta[0] = (uint64_t)(int64_t)fd;
    return true;
}

static inline bool el_std_net_tcp_read(int64_t fd, void* buf, int64_t cap, void* out_meta) {
    uint64_t* meta = (uint64_t*)out_meta;
    if (cap <= 0 || !buf) {
        meta[0] = 0;
        return true;
    }
    for (;;) {
        ssize_t n = recv((int)fd, buf, (size_t)cap, 0);
        if (n >= 0) {
            meta[0] = (uint64_t)n;
            return true;
        }
        if (errno == EINTR) continue;
        el_std_net_set_err(meta, strerror(errno));
        return false;
    }
}

static inline bool el_std_net_tcp_write(int64_t fd, void* buf, int64_t len, void* out_meta) {
    uint64_t* meta = (uint64_t*)out_meta;
    if (len <= 0 || !buf) {
        meta[0] = 0;
        return true;
    }
    int flags = 0;
#ifdef MSG_NOSIGNAL
    flags = MSG_NOSIGNAL;
#endif
    for (;;) {
        ssize_t n = send((int)fd, buf, (size_t)len, flags);
        if (n >= 0) {
            meta[0] = (uint64_t)n;
            return true;
        }
        if (errno == EINTR) continue;
        el_std_net_set_err(meta, strerror(errno));
        return false;
    }
}

static inline bool el_std_net_set_timeout_ms(int64_t fd, int64_t ms, void* out_meta) {
    uint64_t* meta = (uint64_t*)out_meta;
    struct timeval tv;
    if (ms <= 0) {
        tv.tv_sec = 0;
        tv.tv_usec = 0;
    } else {
        tv.tv_sec = (time_t)(ms / 1000);
        tv.tv_usec = (suseconds_t)((ms % 1000) * 1000);
    }
    if (setsockopt((int)fd, SOL_SOCKET, SO_RCVTIMEO, &tv, sizeof(tv)) != 0
        || setsockopt((int)fd, SOL_SOCKET, SO_SNDTIMEO, &tv, sizeof(tv)) != 0) {
        el_std_net_set_err(meta, strerror(errno));
        return false;
    }
    return true;
}

static inline void el_std_net_close(int64_t fd) {
    if (fd >= 0) {
        close((int)fd);
    }
}

static inline bool el_std_net_udp_bind(void* host_ptr, int64_t host_len, int64_t port, void* out_meta) {
    uint64_t* meta = (uint64_t*)out_meta;
    struct addrinfo* res = NULL;
    if (!el_std_net_resolve(host_ptr, host_len, port, SOCK_DGRAM, AI_PASSIVE, &res, meta)) {
        return false;
    }
    int fd = -1;
    int last_err = EINVAL;
    for (struct addrinfo* p = res; p != NULL; p = p->ai_next) {
        int s = socket(p->ai_family, p->ai_socktype, p->ai_protocol);
        if (s < 0) {
            last_err = errno;
            continue;
        }
        int yes = 1;
        setsockopt(s, SOL_SOCKET, SO_REUSEADDR, &yes, sizeof(yes));
        if (bind(s, p->ai_addr, p->ai_addrlen) == 0) {
            fd = s;
            break;
        }
        last_err = errno;
        close(s);
    }
    freeaddrinfo(res);
    if (fd < 0) {
        el_std_net_set_err(meta, strerror(last_err));
        return false;
    }
    meta[0] = (uint64_t)(int64_t)fd;
    return true;
}

static inline bool el_std_net_udp_send_to(
    int64_t fd,
    void* data,
    int64_t len,
    void* host_ptr,
    int64_t host_len,
    int64_t port,
    void* out_meta
) {
    uint64_t* meta = (uint64_t*)out_meta;
    struct addrinfo* res = NULL;
    if (!el_std_net_resolve(host_ptr, host_len, port, SOCK_DGRAM, 0, &res, meta)) {
        return false;
    }
    const void* payload = (data && len > 0) ? data : "";
    size_t ulen = len > 0 ? (size_t)len : 0;
    ssize_t n = -1;
    for (;;) {
        n = sendto((int)fd, payload, ulen, 0, res->ai_addr, res->ai_addrlen);
        if (n >= 0) break;
        if (errno == EINTR) continue;
        int err = errno;
        freeaddrinfo(res);
        el_std_net_set_err(meta, strerror(err));
        return false;
    }
    freeaddrinfo(res);
    meta[0] = (uint64_t)n;
    return true;
}

static inline bool el_std_net_udp_recv_from(int64_t fd, void* buf, int64_t cap, void* out_meta) {
    uint64_t* meta = (uint64_t*)out_meta;
    if (cap <= 0 || !buf) {
        el_std_net_set_err(meta, "buffer capacity must be positive");
        return false;
    }
    struct sockaddr_storage ss;
    socklen_t slen = sizeof(ss);
    ssize_t n = -1;
    for (;;) {
        slen = sizeof(ss);
        n = recvfrom((int)fd, buf, (size_t)cap, 0, (struct sockaddr*)&ss, &slen);
        if (n >= 0) break;
        if (errno == EINTR) continue;
        el_std_net_set_err(meta, strerror(errno));
        return false;
    }
    char host_buf[NI_MAXHOST];
    char serv_buf[NI_MAXSERV];
    host_buf[0] = '\0';
    serv_buf[0] = '\0';
    if (getnameinfo(
            (const struct sockaddr*)&ss,
            slen,
            host_buf,
            sizeof(host_buf),
            serv_buf,
            sizeof(serv_buf),
            NI_NUMERICHOST | NI_NUMERICSERV
        ) != 0) {
        el_std_net_set_err(meta, "failed to format peer address");
        return false;
    }
    size_t hlen = strlen(host_buf);
    char* hcopy = (char*)malloc(hlen + 1);
    if (!hcopy) {
        fprintf(stderr, "elephant panic: out of memory\n");
        exit(1);
    }
    memcpy(hcopy, host_buf, hlen + 1);
    meta[0] = (uint64_t)n;
    meta[1] = (uint64_t)(uintptr_t)hcopy;
    meta[2] = (uint64_t)hlen;
    meta[3] = (uint64_t)(int64_t)atoi(serv_buf);
    return true;
}

#endif
