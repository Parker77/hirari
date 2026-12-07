package main

import (
	"flag"
	"fmt"
	"os/exec"
	"path/filepath"
	"runtime"
	"strings"
)

func runAndroidRust(args []string) error {
	fs := flag.NewFlagSet("android-rust", flag.ExitOnError)
	targetsFlag := fs.String("targets", "arm64-v8a,x86_64", "Comma-separated Android ABIs to build")
	bindingsOnly := fs.Bool("bindings-only", false, "Generate Kotlin bindings using the host library without cross-compiling Android .so files")
	if err := fs.Parse(args); err != nil {
		return err
	}

	root, err := repoRoot()
	if err != nil {
		return err
	}
	androidApp := filepath.Join(root, "apps", "android", "app", "src", "main")
	jniLibsDir := filepath.Join(androidApp, "jniLibs")
	kotlinOutDir := filepath.Join(androidApp, "java")

	if *bindingsOnly {
		if err := runCommand(root, "cargo", "build", "--release", "-p", "hirari-uniffi"); err != nil {
			return err
		}
		libName := "libhirari_uniffi.so"
		if runtime.GOOS == "windows" {
			libName = "hirari_uniffi.dll"
		} else if runtime.GOOS == "darwin" {
			libName = "libhirari_uniffi.dylib"
		}
		hostLib := filepath.Join(root, "target", "release", libName)
		if err := runCommand(root, "cargo",
			"run", "-p", "hirari-uniffi", "--bin", "uniffi-bindgen", "--",
			"generate", "--library", hostLib, "--language", "kotlin", "--out-dir", kotlinOutDir,
		); err != nil {
			return err
		}
		fmt.Printf("Generated Kotlin UniFFI bindings -> %s\n", filepath.Join(kotlinOutDir, "uniffi", "hirari_uniffi"))
		return nil
	}

	if _, err := exec.LookPath("cargo-ndk"); err != nil {
		return fmt.Errorf("cargo-ndk not found. Install it with:\n  cargo install cargo-ndk\n  rustup target add aarch64-linux-android x86_64-linux-android")
	}

	var targets []string
	for _, t := range strings.Split(*targetsFlag, ",") {
		t = strings.TrimSpace(t)
		if t != "" {
			targets = append(targets, t)
		}
	}
	if len(targets) == 0 {
		return fmt.Errorf("no Android ABI targets specified")
	}

	ndkArgs := []string{"ndk", "-o", jniLibsDir}
	for _, abi := range targets {
		ndkArgs = append(ndkArgs, "-t", abi)
	}
	ndkArgs = append(ndkArgs, "build", "--release", "-p", "hirari-uniffi")
	if err := runCommand(root, "cargo", ndkArgs...); err != nil {
		return err
	}

	// Release .so files are stripped (profile.release strip = true), which removes
	// UNIFFI_META_* symbols. Build the unstripped debug host library to extract metadata.
	if err := runCommand(root, "cargo", "build", "-p", "hirari-uniffi"); err != nil {
		return err
	}
	libName := "libhirari_uniffi.so"
	if runtime.GOOS == "windows" {
		libName = "hirari_uniffi.dll"
	} else if runtime.GOOS == "darwin" {
		libName = "libhirari_uniffi.dylib"
	}
	hostLib := filepath.Join(root, "target", "debug", libName)
	if err := runCommand(root, "cargo",
		"run", "-p", "hirari-uniffi", "--bin", "uniffi-bindgen", "--",
		"generate", "--library", hostLib, "--language", "kotlin", "--out-dir", kotlinOutDir,
	); err != nil {
		return err
	}
	fmt.Println("Android Rust libraries and Kotlin bindings built successfully.")
	return nil
}
