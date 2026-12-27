#include <stdint.h>
#include <stdio.h>
#include <stdlib.h>

static void stencil_step(const double *a, double *restrict b, int64_t n) {
  int64_t i = 1;
  while (i < n - 1) {
    b[i] = 0.25 * a[i - 1] + 0.5 * a[i] + 0.25 * a[i + 1];
    i += 1;
  }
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
  int64_t n = argc > 1 ? parse_arg_i64(argv[1], 200000) : 200000;
  int64_t steps = argc > 2 ? parse_arg_i64(argv[2], 500) : 500;
  double *a = (double *)calloc((size_t)n, sizeof(double));
  double *b = (double *)calloc((size_t)n, sizeof(double));
  if (a == NULL || b == NULL) {
    return 1;
  }
  for (int64_t i = 0; i < n; i++) {
    a[i] = (double)(i % 101) * 0.5;
  }
  for (int64_t s = 0; s < steps; s++) {
    stencil_step(a, b, n);
    double *tmp = a;
    a = b;
    b = tmp;
  }
  double sum = 0.0;
  for (int64_t i = 0; i < n; i++) {
    sum += a[i];
  }
  printf("mid=%.6f sum=%.6f\n", a[n / 2], sum);
  free(a);
  free(b);
  return 0;
}
