#include <math.h>
#include <stdint.h>
#include <stdio.h>
#include <stdlib.h>

typedef struct Body {
  double x;
  double y;
  double z;
  double vx;
  double vy;
  double vz;
  double mass;
} Body;

static const double SOLAR_MASS = 39.47841760435743;
static const double DAYS = 365.24;

static Body planet(double x, double y, double z, double vx, double vy, double vz, double m) {
  Body b = {x, y, z, vx * DAYS, vy * DAYS, vz * DAYS, m * SOLAR_MASS};
  return b;
}

static void init_bodies(Body bs[5]) {
  bs[0] = (Body){0.0, 0.0, 0.0, 0.0, 0.0, 0.0, SOLAR_MASS};
  bs[1] = planet(4.84143144246472090, -1.16032004402742839, -0.103622044471123109, 0.00166007664274403694, 0.00769901118419740425, -0.0000690460016972063023, 0.000954791938424326609);
  bs[2] = planet(8.34336671824457987, 4.12479856412430479, -0.403523417114321381, -0.00276742510726862411, 0.00499852801234917238, 0.0000230417297573763929, 0.000285885980666130812);
  bs[3] = planet(12.8943695621391310, -15.1111514016986312, -0.223307578892655734, 0.00296460137564761618, 0.00237847173959480950, -0.0000296589568540237556, 0.0000436624404335156298);
  bs[4] = planet(15.3796971148509165, -25.9193146099879641, 0.179258772950371181, 0.00268067772490389322, 0.00162824170038242295, -0.0000951592254519715870, 0.0000515138902046611451);
}

static void offset_momentum(Body bs[5]) {
  double px = 0.0;
  double py = 0.0;
  double pz = 0.0;
  for (int i = 0; i < 5; i++) {
    px += bs[i].vx * bs[i].mass;
    py += bs[i].vy * bs[i].mass;
    pz += bs[i].vz * bs[i].mass;
  }
  bs[0].vx = -px / SOLAR_MASS;
  bs[0].vy = -py / SOLAR_MASS;
  bs[0].vz = -pz / SOLAR_MASS;
}

static double energy(const Body bs[5]) {
  double e = 0.0;
  for (int i = 0; i < 5; i++) {
    Body b = bs[i];
    e += 0.5 * b.mass * (b.vx * b.vx + b.vy * b.vy + b.vz * b.vz);
    for (int j = i + 1; j < 5; j++) {
      Body c = bs[j];
      double dx = b.x - c.x;
      double dy = b.y - c.y;
      double dz = b.z - c.z;
      e -= b.mass * c.mass / sqrt(dx * dx + dy * dy + dz * dz);
    }
  }
  return e;
}

static void advance(Body bs[5], double dt) {
  for (int i = 0; i < 5; i++) {
    for (int j = i + 1; j < 5; j++) {
      double dx = bs[i].x - bs[j].x;
      double dy = bs[i].y - bs[j].y;
      double dz = bs[i].z - bs[j].z;
      double d2 = dx * dx + dy * dy + dz * dz;
      double mag = dt / (d2 * sqrt(d2));
      double mi = bs[i].mass;
      double mj = bs[j].mass;
      bs[i].vx -= dx * mj * mag;
      bs[i].vy -= dy * mj * mag;
      bs[i].vz -= dz * mj * mag;
      bs[j].vx += dx * mi * mag;
      bs[j].vy += dy * mi * mag;
      bs[j].vz += dz * mi * mag;
    }
  }
  for (int i = 0; i < 5; i++) {
    bs[i].x += dt * bs[i].vx;
    bs[i].y += dt * bs[i].vy;
    bs[i].z += dt * bs[i].vz;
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
  int64_t steps = argc > 1 ? parse_arg_i64(argv[1], 5000000) : 5000000;
  Body bs[5];
  init_bodies(bs);
  offset_momentum(bs);
  printf("%.9f\n", energy(bs));
  for (int64_t i = 0; i < steps; i++) {
    advance(bs, 0.01);
  }
  printf("%.9f\n", energy(bs));
  return 0;
}
