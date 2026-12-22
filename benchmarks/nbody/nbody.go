package main

import (
	"fmt"
	"math"
	"os"
	"strconv"
)

const (
	solarMass = 39.47841760435743
	days      = 365.24
)

type Body struct {
	x, y, z, vx, vy, vz, mass float64
}

func planet(x, y, z, vx, vy, vz, m float64) Body {
	return Body{x, y, z, vx * days, vy * days, vz * days, m * solarMass}
}

func makeBodies() [5]Body {
	return [5]Body{
		{0.0, 0.0, 0.0, 0.0, 0.0, 0.0, solarMass},
		planet(4.84143144246472090, -1.16032004402742839, -0.103622044471123109, 0.00166007664274403694, 0.00769901118419740425, -0.0000690460016972063023, 0.000954791938424326609),
		planet(8.34336671824457987, 4.12479856412430479, -0.403523417114321381, -0.00276742510726862411, 0.00499852801234917238, 0.0000230417297573763929, 0.000285885980666130812),
		planet(12.8943695621391310, -15.1111514016986312, -0.223307578892655734, 0.00296460137564761618, 0.00237847173959480950, -0.0000296589568540237556, 0.0000436624404335156298),
		planet(15.3796971148509165, -25.9193146099879641, 0.179258772950371181, 0.00268067772490389322, 0.00162824170038242295, -0.0000951592254519715870, 0.0000515138902046611451),
	}
}

func offsetMomentum(bs *[5]Body) {
	var px, py, pz float64
	for i := 0; i < 5; i++ {
		px += bs[i].vx * bs[i].mass
		py += bs[i].vy * bs[i].mass
		pz += bs[i].vz * bs[i].mass
	}
	bs[0].vx = -px / solarMass
	bs[0].vy = -py / solarMass
	bs[0].vz = -pz / solarMass
}

func energy(bs *[5]Body) float64 {
	var e float64
	for i := 0; i < 5; i++ {
		b := bs[i]
		e += 0.5 * b.mass * (b.vx*b.vx + b.vy*b.vy + b.vz*b.vz)
		for j := i + 1; j < 5; j++ {
			c := bs[j]
			dx := b.x - c.x
			dy := b.y - c.y
			dz := b.z - c.z
			e -= b.mass * c.mass / math.Sqrt(dx*dx+dy*dy+dz*dz)
		}
	}
	return e
}

func advance(bs *[5]Body, dt float64) {
	for i := 0; i < 5; i++ {
		for j := i + 1; j < 5; j++ {
			dx := bs[i].x - bs[j].x
			dy := bs[i].y - bs[j].y
			dz := bs[i].z - bs[j].z
			d2 := dx*dx + dy*dy + dz*dz
			mag := dt / (d2 * math.Sqrt(d2))
			mi := bs[i].mass
			mj := bs[j].mass
			bs[i].vx -= dx * mj * mag
			bs[i].vy -= dy * mj * mag
			bs[i].vz -= dz * mj * mag
			bs[j].vx += dx * mi * mag
			bs[j].vy += dy * mi * mag
			bs[j].vz += dz * mi * mag
		}
	}
	for i := 0; i < 5; i++ {
		bs[i].x += dt * bs[i].vx
		bs[i].y += dt * bs[i].vy
		bs[i].z += dt * bs[i].vz
	}
}

func main() {
	steps := 5000000
	if len(os.Args) > 1 {
		if n, err := strconv.Atoi(os.Args[1]); err == nil {
			steps = n
		}
	}
	bs := makeBodies()
	offsetMomentum(&bs)
	fmt.Printf("%.9f\n", energy(&bs))
	for i := 0; i < steps; i++ {
		advance(&bs, 0.01)
	}
	fmt.Printf("%.9f\n", energy(&bs))
}
