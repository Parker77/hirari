package main

import (
	"fmt"
	"os"
)

func usage() {
	fmt.Fprintln(os.Stderr, `Hirari helper tools (Go)

Usage:
  go run -C scripts . <command> [flags]

Commands:
  unidic         Download and extract UniDic-CWJ 3.1.1 for Vibrato
  dictionaries   Download and compile FOSS dictionaries into hirari_dict.db
  filters        Download FOSS adblock filter lists and compile hirari_filters.dat
  icon           Generate multi-resolution Windows apps/windows/assets/hirari.ico
  android-rust   Build Android libhirari_uniffi.so and Kotlin UniFFI bindings

Run "go run -C scripts . <command> -h" for command-specific flags.`)
}

func main() {
	if len(os.Args) < 2 {
		usage()
		os.Exit(1)
	}

	cmd := os.Args[1]
	args := os.Args[2:]

	var err error
	switch cmd {
	case "unidic":
		err = runUnidic(args)
	case "dictionaries":
		err = runDictionaries(args)
	case "filters":
		err = runFilters(args)
	case "icon":
		err = runIcon(args)
	case "android-rust":
		err = runAndroidRust(args)
	case "-h", "--help", "help":
		usage()
		return
	default:
		fmt.Fprintf(os.Stderr, "Unknown command: %s\n\n", cmd)
		usage()
		os.Exit(1)
	}

	if err != nil {
		fmt.Fprintf(os.Stderr, "Error: %v\n", err)
		os.Exit(1)
	}
}
