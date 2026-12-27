#include <stdint.h>
#include <stdio.h>
#include <stdlib.h>
#include <string.h>

typedef struct Slice {
  const char *ptr;
  size_t len;
} Slice;

typedef struct Entry {
  char *word;
  size_t len;
  int64_t count;
} Entry;

typedef struct Table {
  uint8_t *states;
  Entry *entries;
  size_t len;
  size_t cap;
} Table;

static uint64_t hash_bytes(const char *s, size_t len) {
  uint64_t h = 14695981039346656037ULL;
  for (size_t i = 0; i < len; i++) {
    h ^= (uint8_t)s[i];
    h *= 1099511628211ULL;
  }
  return h;
}

static void table_grow(Table *t, size_t new_cap) {
  uint8_t *ns = (uint8_t *)calloc(new_cap, 1);
  Entry *ne = (Entry *)calloc(new_cap, sizeof(Entry));
  if (ns == NULL || ne == NULL) {
    exit(1);
  }
  size_t mask = new_cap - 1;
  for (size_t i = 0; i < t->cap; i++) {
    if (t->states[i] == 1) {
      size_t idx = (size_t)(hash_bytes(t->entries[i].word, t->entries[i].len) & mask);
      while (ns[idx] == 1) {
        idx = (idx + 1) & mask;
      }
      ns[idx] = 1;
      ne[idx] = t->entries[i];
    }
  }
  free(t->states);
  free(t->entries);
  t->states = ns;
  t->entries = ne;
  t->cap = new_cap;
}

static void table_inc(Table *t, const char *s, size_t len) {
  if (t->cap == 0) {
    table_grow(t, 16);
  } else if ((t->len + 1) * 10 >= t->cap * 7) {
    table_grow(t, t->cap * 2);
  }
  size_t mask = t->cap - 1;
  size_t idx = (size_t)(hash_bytes(s, len) & mask);
  while (t->states[idx] == 1) {
    if (t->entries[idx].len == len && memcmp(t->entries[idx].word, s, len) == 0) {
      t->entries[idx].count += 1;
      return;
    }
    idx = (idx + 1) & mask;
  }
  char *copy = (char *)malloc(len + 1);
  if (copy == NULL) {
    exit(1);
  }
  memcpy(copy, s, len);
  copy[len] = '\0';
  t->states[idx] = 1;
  t->entries[idx].word = copy;
  t->entries[idx].len = len;
  t->entries[idx].count = 1;
  t->len += 1;
}

static int is_word_byte(unsigned char b) {
  return (b >= 'a' && b <= 'z') || (b >= 'A' && b <= 'Z') || (b >= '0' && b <= '9') || b == '_';
}

static int cmp_entry(const void *pa, const void *pb) {
  const Entry *a = (const Entry *)pa;
  const Entry *b = (const Entry *)pb;
  if (a->count != b->count) {
    return a->count < b->count ? 1 : -1;
  }
  return strcmp(a->word, b->word);
}

static int64_t parse_arg_i64(const char *s, int64_t fallback) {
  if (s == NULL || *s == '\0') {
    return fallback;
  }
  char *end = NULL;
  long long v = strtoll(s, &end, 10);
  if (end == s || *end != '\0') {
    return fallback;
  }
  return (int64_t)v;
}

int main(int argc, char **argv) {
  static const char *bases[32] = {
    "alpha", "beta", "gamma", "delta", "epsilon", "zeta", "eta", "theta",
    "iota", "kappa", "lambda", "mu", "nu", "xi", "omicron", "pi",
    "rho", "sigma", "tau", "upsilon", "phi", "chi", "psi", "omega",
    "oak", "pine", "maple", "birch", "cedar", "spruce", "ash", "elm",
  };
  int64_t n_words = argc > 1 ? parse_arg_i64(argv[1], 1500000) : 1500000;
  char vocab[128][32];
  size_t vlen[128];
  for (int i = 0; i < 128; i++) {
    int grp = i / 32;
    if (grp == 0) {
      vlen[i] = (size_t)snprintf(vocab[i], sizeof(vocab[i]), "%s", bases[i % 32]);
    } else {
      vlen[i] = (size_t)snprintf(vocab[i], sizeof(vocab[i]), "%s%d", bases[i % 32], grp);
    }
  }
  size_t cap = (size_t)n_words * 10 + 16;
  char *corpus = (char *)malloc(cap);
  if (corpus == NULL) {
    return 1;
  }
  size_t pos = 0;
  uint64_t state = 0x123456789ABCDEF0ULL;
  for (int64_t i = 0; i < n_words; i++) {
    state = state * 6364136223846793005ULL + 1442695040888963407ULL;
    int64_t r = (int64_t)((state >> 33) & 0x7FFFULL);
    int idx = (int)((r * r) % 128);
    if (i > 0) {
      if (i % 12 == 0) {
        corpus[pos++] = ',';
        corpus[pos++] = ' ';
      } else if (i % 29 == 0) {
        corpus[pos++] = '.';
        corpus[pos++] = ' ';
      } else {
        corpus[pos++] = ' ';
      }
    }
    memcpy(corpus + pos, vocab[idx], vlen[idx]);
    pos += vlen[idx];
  }
  corpus[pos] = '\0';

  Table counts = {0};
  size_t i = 0;
  while (i < pos) {
    while (i < pos && !is_word_byte((unsigned char)corpus[i])) {
      i += 1;
    }
    size_t start = i;
    while (i < pos && is_word_byte((unsigned char)corpus[i])) {
      i += 1;
    }
    if (i > start) {
      table_inc(&counts, corpus + start, i - start);
    }
  }

  Entry *arr = (Entry *)malloc(counts.len * sizeof(Entry));
  size_t out_n = 0;
  for (size_t k = 0; k < counts.cap; k++) {
    if (counts.states[k] == 1) {
      arr[out_n++] = counts.entries[k];
    }
  }
  qsort(arr, out_n, sizeof(Entry), cmp_entry);
  printf("distinct=%zu", out_n);
  size_t top = out_n < 5 ? out_n : 5;
  for (size_t k = 0; k < top; k++) {
    printf(" %s:%lld", arr[k].word, (long long)arr[k].count);
  }
  printf("\n");
  for (size_t k = 0; k < out_n; k++) {
    free(arr[k].word);
  }
  free(arr);
  free(counts.states);
  free(counts.entries);
  free(corpus);
  return 0;
}
