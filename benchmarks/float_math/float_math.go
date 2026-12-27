package main

import (
	"fmt"
	"math"
	"os"
	"strconv"
)

func mathLoop(n int) float64 {
	acc := 0.0
	for i := 1; i <= n; i++ {
		x := float64(i)*0.000001 + 0.1
		s := math.Sqrt(x)
		t := math.Sin(s) + math.Cos(x)
		e := math.Exp(t * 0.1)
		l := math.Log(e + 1.0)
		acc += math.Floor(l*100.0)*0.01 + s
	}
	return acc
}

func f32AxpyDot(x, y []float32, a float32, n int) float64 {
	for i := 0; i < n; i++ {
		y[i] = y[i] + a*x[i]
	}
	dot := 0.0
	for i := 0; i < n; i++ {
		dot += float64(x[i] * y[i])
	}
	return dot
}

func main() {
	n := 2000000
	if len(os.Args) > 1 {
		if v, err := strconv.Atoi(os.Args[1]); err == nil {
			n = v
		}
	}
	m := 4000000
	x := make([]float32, m)
	y := make([]float32, m)
	for i := 0; i < m; i++ {
		x[i] = float32(i%97) * 0.01
		y[i] = float32(i%53) * 0.02
	}
	msum := mathLoop(n)
	dot := f32AxpyDot(x, y, 1.5, m)
	fmt.Printf("math=%.6f dot=%.6f\n", msum, dot)
}
