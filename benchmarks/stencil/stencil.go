package main

import (
	"fmt"
	"os"
	"strconv"
)

func stencilStep(a, b []float64, n int) {
	i := 1
	for i < n-1 {
		b[i] = 0.25*a[i-1] + 0.5*a[i] + 0.25*a[i+1]
		i++
	}
}

func main() {
	n := 200000
	steps := 500
	if len(os.Args) > 1 {
		if v, err := strconv.Atoi(os.Args[1]); err == nil {
			n = v
		}
	}
	if len(os.Args) > 2 {
		if v, err := strconv.Atoi(os.Args[2]); err == nil {
			steps = v
		}
	}
	a := make([]float64, n)
	b := make([]float64, n)
	for i := 0; i < n; i++ {
		a[i] = float64(i%101) * 0.5
	}
	for s := 0; s < steps; s++ {
		stencilStep(a, b, n)
		a, b = b, a
	}
	sum := 0.0
	for i := 0; i < n; i++ {
		sum += a[i]
	}
	fmt.Printf("mid=%.6f sum=%.6f\n", a[n/2], sum)
}
