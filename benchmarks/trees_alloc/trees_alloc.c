#include <stdint.h>
#include <stdio.h>
#include <stdlib.h>
#include <string.h>

typedef struct Node {
  struct Node *l;
  struct Node *r;
} Node;

typedef struct Slab {
  struct Slab *next;
  size_t used;
  size_t cap;
  Node nodes[];
} Slab;

typedef struct Arena {
  Slab *head;
  Slab *cur;
} Arena;

static Slab *new_slab(size_t cap) {
  Slab *s = (Slab *)malloc(sizeof(Slab) + cap * sizeof(Node));
  if (s == NULL) {
    exit(1);
  }
  s->next = NULL;
  s->used = 0;
  s->cap = cap;
  return s;
}

static Node *arena_alloc_node(Arena *a, Node *l, Node *r) {
  if (a->cur == NULL || a->cur->used >= a->cur->cap) {
    if (a->cur != NULL && a->cur->next != NULL) {
      a->cur = a->cur->next;
    } else {
      Slab *s = new_slab(4096);
      if (a->head == NULL) {
        a->head = s;
      } else {
        a->cur->next = s;
      }
      a->cur = s;
    }
  }
  Node *n = &a->cur->nodes[a->cur->used++];
  n->l = l;
  n->r = r;
  return n;
}

static void arena_reset(Arena *a) {
  for (Slab *s = a->head; s != NULL; s = s->next) {
    s->used = 0;
  }
  a->cur = a->head;
}

static void arena_free(Arena *a) {
  Slab *s = a->head;
  while (s != NULL) {
    Slab *next = s->next;
    free(s);
    s = next;
  }
}

static Node *make_box(int depth) {
  Node *n = (Node *)malloc(sizeof(Node));
  if (n == NULL) {
    exit(1);
  }
  if (depth == 0) {
    n->l = (Node *)calloc(1, sizeof(Node));
    n->r = (Node *)calloc(1, sizeof(Node));
  } else {
    n->l = make_box(depth - 1);
    n->r = make_box(depth - 1);
  }
  return n;
}

static int64_t check_tree(const Node *n) {
  if (n->l == NULL) {
    return 0;
  }
  return 1 + check_tree(n->l) + check_tree(n->r);
}

static void free_box(Node *n) {
  if (n == NULL) {
    return;
  }
  if (n->l != NULL) {
    free_box(n->l);
    free_box(n->r);
  }
  free(n);
}

static Node *make_arena(Arena *a, int depth) {
  if (depth == 0) {
    Node *l = arena_alloc_node(a, NULL, NULL);
    Node *r = arena_alloc_node(a, NULL, NULL);
    return arena_alloc_node(a, l, r);
  }
  Node *l = make_arena(a, depth - 1);
  Node *r = make_arena(a, depth - 1);
  return arena_alloc_node(a, l, r);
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
  const char *mode = argc > 1 ? argv[1] : "all";
  int depth = argc > 2 ? (int)parse_arg_i64(argv[2], 16) : 16;
  int iters = argc > 3 ? (int)parse_arg_i64(argv[3], 8) : 8;
  int do_box = strcmp(mode, "box") == 0 || strcmp(mode, "all") == 0;
  int do_arena = strcmp(mode, "arena") == 0 || strcmp(mode, "all") == 0;
  int64_t bt = 0;
  int64_t at = 0;
  if (do_box) {
    for (int i = 0; i < iters; i++) {
      Node *t = make_box(depth);
      bt += check_tree(t);
      free_box(t);
    }
  }
  if (do_arena) {
    Arena a = {0};
    for (int i = 0; i < iters; i++) {
      Node *t = make_arena(&a, depth);
      at += check_tree(t);
      arena_reset(&a);
    }
    arena_free(&a);
  }
  if (strcmp(mode, "box") == 0) {
    printf("box=%lld\n", (long long)bt);
  } else if (strcmp(mode, "arena") == 0) {
    printf("arena=%lld\n", (long long)at);
  } else {
    printf("box=%lld arena=%lld\n", (long long)bt, (long long)at);
  }
  return 0;
}
