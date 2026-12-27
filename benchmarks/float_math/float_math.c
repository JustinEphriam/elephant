#include <math.h>
#include <stdint.h>
#include <stdio.h>
#include <stdlib.h>

static double math_loop(int64_t n) {
  double acc = 0.0;
  for (int64_t i = 1; i <= n; i++) {
    double x = (double)i * 0.000001 + 0.1;
    double s = sqrt(x);
    double t = sin(s) + cos(x);
    double e = exp(t * 0.1);
    double l = log(e + 1.0);
    acc += floor(l * 100.0) * 0.01 + s;
  }
  return acc;
}

static double f32_axpy_dot(const float *x, float *restrict y, float a, int64_t n) {
  for (int64_t i = 0; i < n; i++) {
    y[i] = y[i] + a * x[i];
  }
  double dot = 0.0;
  for (int64_t i = 0; i < n; i++) {
    dot += (double)(x[i] * y[i]);
  }
  return dot;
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
  int64_t n = argc > 1 ? parse_arg_i64(argv[1], 2000000) : 2000000;
  int64_t m = 4000000;
  float *x = (float *)calloc((size_t)m, sizeof(float));
  float *y = (float *)calloc((size_t)m, sizeof(float));
  if (x == NULL || y == NULL) {
    return 1;
  }
  for (int64_t i = 0; i < m; i++) {
    x[i] = (float)(i % 97) * 0.01f;
    y[i] = (float)(i % 53) * 0.02f;
  }
  double msum = math_loop(n);
  double dot = f32_axpy_dot(x, y, 1.5f, m);
  printf("math=%.6f dot=%.6f\n", msum, dot);
  free(x);
  free(y);
  return 0;
}
