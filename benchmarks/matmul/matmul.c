#include <stdint.h>
#include <stdio.h>
#include <stdlib.h>

static void matmul_ikj(const double *a, const double *b, double *restrict c, int64_t n) {
  for (int64_t i = 0; i < n; i++) {
    int64_t row_i = i * n;
    for (int64_t k = 0; k < n; k++) {
      double aik = a[row_i + k];
      int64_t row_k = k * n;
      for (int64_t j = 0; j < n; j++) {
        c[row_i + j] = c[row_i + j] + aik * b[row_k + j];
      }
    }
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
  int64_t n = argc > 1 ? parse_arg_i64(argv[1], 512) : 512;
  int64_t total = n * n;
  double *a = (double *)calloc((size_t)total, sizeof(double));
  double *b = (double *)calloc((size_t)total, sizeof(double));
  double *c = (double *)calloc((size_t)total, sizeof(double));
  if (a == NULL || b == NULL || c == NULL) {
    return 1;
  }
  for (int64_t i = 0; i < n; i++) {
    int64_t row = i * n;
    for (int64_t j = 0; j < n; j++) {
      a[row + j] = (double)((i * 131 + j * 17) % 97) * 0.01;
      b[row + j] = (double)((i * 31 + j * 73) % 89) * 0.01;
    }
  }
  matmul_ikj(a, b, c, n);
  double sum = 0.0;
  for (int64_t i = 0; i < total; i++) {
    sum += c[i];
  }
  printf("sum=%.6f\n", sum);
  free(a);
  free(b);
  free(c);
  return 0;
}
