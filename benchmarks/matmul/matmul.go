package main

import (
	"fmt"
	"os"
	"strconv"
)

func matmulIKJ(a, b, c []float64, n int) {
	for i := 0; i < n; i++ {
		rowI := i * n
		for k := 0; k < n; k++ {
			aik := a[rowI+k]
			rowK := k * n
			for j := 0; j < n; j++ {
				c[rowI+j] = c[rowI+j] + aik*b[rowK+j]
			}
		}
	}
}

func main() {
	n := 512
	if len(os.Args) > 1 {
		if v, err := strconv.Atoi(os.Args[1]); err == nil {
			n = v
		}
	}
	total := n * n
	a := make([]float64, total)
	b := make([]float64, total)
	c := make([]float64, total)
	for i := 0; i < n; i++ {
		row := i * n
		for j := 0; j < n; j++ {
			a[row+j] = float64((i*131+j*17)%97) * 0.01
			b[row+j] = float64((i*31+j*73)%89) * 0.01
		}
	}
	matmulIKJ(a, b, c, n)
	sum := 0.0
	for i := 0; i < total; i++ {
		sum += c[i]
	}
	fmt.Printf("sum=%.6f\n", sum)
}
