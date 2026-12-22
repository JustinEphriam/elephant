package main

import (
	"fmt"
	"os"
	"strconv"
)

func main() {
	limit := 20000000
	if len(os.Args) > 1 {
		if n, err := strconv.Atoi(os.Args[1]); err == nil {
			limit = n
		}
	}
	isPrime := make([]uint8, limit+1)
	for i := range isPrime {
		isPrime[i] = 1
	}
	isPrime[0] = 0
	isPrime[1] = 0
	for i := 2; i*i <= limit; i++ {
		if isPrime[i] == 1 {
			for j := i * i; j <= limit; j += i {
				isPrime[j] = 0
			}
		}
	}
	var count, sum uint64
	for p := 2; p <= limit; p++ {
		if isPrime[p] == 1 {
			count++
			sum += uint64(p)
		}
	}
	fmt.Printf("count=%d sum=%d\n", count, sum)
}
