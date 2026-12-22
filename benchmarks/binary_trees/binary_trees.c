#include <inttypes.h>
#include <stdint.h>
#include <stdio.h>
#include <stdlib.h>

typedef struct Tree {
  struct Tree *left;
  struct Tree *right;
} Tree;

static Tree *make_leaf(void) {
  Tree *t = (Tree *)malloc(sizeof(Tree));
  if (t == NULL) {
    exit(1);
  }
  t->left = NULL;
  t->right = NULL;
  return t;
}

static Tree *make_tree(int depth) {
  Tree *t = (Tree *)malloc(sizeof(Tree));
  if (t == NULL) {
    exit(1);
  }
  if (depth == 0) {
    t->left = make_leaf();
    t->right = make_leaf();
  } else {
    t->left = make_tree(depth - 1);
    t->right = make_tree(depth - 1);
  }
  return t;
}

static int64_t check_tree(const Tree *t) {
  if (t->left == NULL) {
    return 0;
  }
  return 1 + check_tree(t->left) + check_tree(t->right);
}

static void free_tree(Tree *t) {
  if (t == NULL) {
    return;
  }
  free_tree(t->left);
  free_tree(t->right);
  free(t);
}

static int parse_arg_int(const char *s, int fallback) {
  if (s == NULL || *s == '\0') {
    return fallback;
  }
  char *end = NULL;
  long v = strtol(s, &end, 10);
  if (end == s || *end != '\0') {
    return fallback;
  }
  return (int)v;
}

int main(int argc, char **argv) {
  int n = argc > 1 ? parse_arg_int(argv[1], 18) : 18;
  int min_depth = 4;
  int max_depth = min_depth + 2 > n ? min_depth + 2 : n;
  int stretch_depth = max_depth + 1;

  Tree *stretch = make_tree(stretch_depth);
  printf("stretch tree of depth %d\t check: %" PRId64 "\n", stretch_depth, check_tree(stretch));
  free_tree(stretch);

  Tree *long_lived = make_tree(max_depth);

  int depth = min_depth;
  while (depth <= max_depth) {
    int64_t iterations = (int64_t)1 << (max_depth - depth + min_depth);
    int64_t total = 0;
    for (int64_t i = 0; i < iterations; i++) {
      Tree *t = make_tree(depth);
      total += check_tree(t);
      free_tree(t);
    }
    printf("%" PRId64 "\t trees of depth %d\t check: %" PRId64 "\n", iterations, depth, total);
    depth += 2;
  }

  printf("long lived tree of depth %d\t check: %" PRId64 "\n", max_depth, check_tree(long_lived));
  free_tree(long_lived);
  return 0;
}
