#define _POSIX_C_SOURCE 200809L

#include <inttypes.h>
#include <pthread.h>
#include <stdint.h>
#include <stdio.h>
#include <stdlib.h>
#include <unistd.h>

typedef struct Task {
  int64_t y_start;
  int64_t y_end;
  int64_t size;
  uint64_t in_set;
  uint64_t total_iters;
} Task;

static void *compute_rows(void *arg) {
  Task *task = (Task *)arg;
  int64_t y_start = task->y_start;
  int64_t y_end = task->y_end;
  int64_t size = task->size;
  int max_iter = 100;
  double inv = 2.0 / (double)size;
  uint64_t in_set = 0;
  uint64_t total_iters = 0;
  for (int64_t y = y_start; y < y_end; y++) {
    double ci = (double)y * inv - 1.0;
    for (int64_t x = 0; x < size; x++) {
      double cr = (double)x * inv - 1.5;
      double zr = 0.0;
      double zi = 0.0;
      int iter = 0;
      while (iter < max_iter) {
        double zr2 = zr * zr;
        double zi2 = zi * zi;
        if (zr2 + zi2 > 4.0) {
          break;
        }
        zi = 2.0 * zr * zi + ci;
        zr = zr2 - zi2 + cr;
        iter += 1;
      }
      total_iters += (uint64_t)iter;
      if (iter == max_iter) {
        in_set += 1;
      }
    }
  }
  task->in_set = in_set;
  task->total_iters = total_iters;
  return NULL;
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
  int64_t size = argc > 1 ? parse_arg_i64(argv[1], 4000) : 4000;
  long ncpu = sysconf(_SC_NPROCESSORS_ONLN);
  int64_t workers = ncpu > 0 ? (int64_t)ncpu : 1;
  int64_t chunk = (size + workers - 1) / workers;
  pthread_t *threads = (pthread_t *)malloc((size_t)workers * sizeof(pthread_t));
  Task *tasks = (Task *)malloc((size_t)workers * sizeof(Task));
  if (threads == NULL || tasks == NULL) {
    free(threads);
    free(tasks);
    return 1;
  }
  int64_t spawned = 0;
  for (int64_t w = 0; w < workers; w++) {
    int64_t ys = w * chunk;
    int64_t ye = ys + chunk < size ? ys + chunk : size;
    if (ys < ye) {
      tasks[spawned].y_start = ys;
      tasks[spawned].y_end = ye;
      tasks[spawned].size = size;
      tasks[spawned].in_set = 0;
      tasks[spawned].total_iters = 0;
      if (pthread_create(&threads[spawned], NULL, compute_rows, &tasks[spawned]) != 0) {
        for (int64_t k = 0; k < spawned; k++) {
          pthread_join(threads[k], NULL);
        }
        free(threads);
        free(tasks);
        return 1;
      }
      spawned += 1;
    }
  }
  uint64_t s = 0;
  uint64_t t = 0;
  for (int64_t k = 0; k < spawned; k++) {
    pthread_join(threads[k], NULL);
    s += tasks[k].in_set;
    t += tasks[k].total_iters;
  }
  free(threads);
  free(tasks);
  printf("in_set=%" PRIu64 " total_iters=%" PRIu64 "\n", s, t);
  return 0;
}
