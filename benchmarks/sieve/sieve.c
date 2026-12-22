#include <inttypes.h>
#include <stdint.h>
#include <stdio.h>
#include <stdlib.h>
#include <string.h>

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
  int64_t limit = argc > 1 ? parse_arg_i64(argv[1], 20000000) : 20000000;
  uint8_t *is_prime = (uint8_t *)malloc((size_t)(limit + 1));
  if (is_prime == NULL) {
    return 1;
  }
  memset(is_prime, 1, (size_t)(limit + 1));
  is_prime[0] = 0;
  is_prime[1] = 0;
  for (int64_t i = 2; i * i <= limit; i++) {
    if (is_prime[i] == 1) {
      for (int64_t j = i * i; j <= limit; j += i) {
        is_prime[j] = 0;
      }
    }
  }
  uint64_t count = 0;
  uint64_t sum = 0;
  for (int64_t p = 2; p <= limit; p++) {
    if (is_prime[p] == 1) {
      count += 1;
      sum += (uint64_t)p;
    }
  }
  printf("count=%" PRIu64 " sum=%" PRIu64 "\n", count, sum);
  free(is_prime);
  return 0;
}
