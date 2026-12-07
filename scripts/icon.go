package main

import (
	"bytes"
	"encoding/binary"
	"flag"
	"fmt"
	"image"
	"image/color"
	"image/png"
	"math"
	"os"
	"path/filepath"
)

type pt struct{ x, y float64 }
type seg struct{ ax, ay, bx, by float64 }

// Colors matching apps/windows/assets/hirari-logo.svg (Kinari seal + Shu-iro ink).
var (
	bgRGBA  = [4]float64{0xFB, 0xF9, 0xF4, 0xFF}
	inkRGBA = [4]float64{0x8B, 0x20, 0x13, 0xFF}
)

// Exact cubic Bezier segments from hirari-logo.svg (64x64 viewBox).
var hiBeziers = [][4]pt{
	{{16.0, 23.5}, {21.0, 20.5}, {25.5, 19.5}, {28.5, 18.5}},
	{{28.5, 18.5}, {23.5, 28.5}, {20.0, 38.5}, {24.5, 44.5}},
	{{24.5, 44.5}, {29.0, 50.2}, {38.5, 47.5}, {42.0, 38.5}},
	{{42.0, 38.5}, {44.8, 31.2}, {43.2, 22.8}, {41.2, 18.2}},
	{{41.2, 18.2}, {44.5, 22.2}, {47.8, 25.2}, {50.8, 26.8}},
}

func sampleBeziers(stepsPerSeg int) []pt {
	pts := make([]pt, 0, len(hiBeziers)*(stepsPerSeg+1))
	for _, b := range hiBeziers {
		p0, p1, p2, p3 := b[0], b[1], b[2], b[3]
		for i := 0; i <= stepsPerSeg; i++ {
			t := float64(i) / float64(stepsPerSeg)
			mt := 1.0 - t
			mt2 := mt * mt
			mt3 := mt2 * mt
			t2 := t * t
			t3 := t2 * t
			x := mt3*p0.x + 3*mt2*t*p1.x + 3*mt*t2*p2.x + t3*p3.x
			y := mt3*p0.y + 3*mt2*t*p1.y + 3*mt*t2*p2.y + t3*p3.y
			pts = append(pts, pt{x, y})
		}
	}
	return pts
}

func distPointToSegmentSq(px, py, ax, ay, bx, by float64) float64 {
	dx := bx - ax
	dy := by - ay
	l2 := dx*dx + dy*dy
	if l2 == 0.0 {
		ex, ey := px-ax, py-ay
		return ex*ex + ey*ey
	}
	t := ((px-ax)*dx + (py-ay)*dy) / l2
	if t < 0.0 {
		t = 0.0
	} else if t > 1.0 {
		t = 1.0
	}
	projX := ax + t*dx
	projY := ay + t*dy
	ex, ey := px-projX, py-projY
	return ex*ex + ey*ey
}

func sdRoundedBox(px, py, cx, cy, hx, hy, r float64) float64 {
	qx := math.Abs(px-cx) - hx + r
	qy := math.Abs(py-cy) - hy + r
	return math.Hypot(math.Max(qx, 0.0), math.Max(qy, 0.0)) + math.Min(math.Max(qx, qy), 0.0) - r
}

func renderIconPNG(size int, polyline []pt) ([]byte, error) {
	// Slightly thicker stroke at tiny 16px size for crisp taskbar legibility.
	strokeR := 2.25
	borderHalf := 1.55
	if size <= 24 {
		strokeR = 2.65
		borderHalf = 1.85
	}
	strokeRSq := strokeR * strokeR

	ss := 2
	if size <= 64 {
		ss = 4
	}
	invSS2 := 1.0 / float64(ss*ss)

	segs := make([]seg, len(polyline)-1)
	for i := 0; i < len(polyline)-1; i++ {
		segs[i] = seg{polyline[i].x, polyline[i].y, polyline[i+1].x, polyline[i+1].y}
	}

	img := image.NewNRGBA(image.Rect(0, 0, size, size))
	scale := 64.0 / float64(size)

	for y := 0; y < size; y++ {
		for x := 0; x < size; x++ {
			var rAcc, gAcc, bAcc, aAcc float64
			for sy := 0; sy < ss; sy++ {
				vy := (float64(y) + (float64(sy)+0.5)/float64(ss)) * scale
				for sx := 0; sx < ss; sx++ {
					vx := (float64(x) + (float64(sx)+0.5)/float64(ss)) * scale
					sd := sdRoundedBox(vx, vy, 32.0, 32.0, 28.0, 28.0, 8.0)
					if sd > borderHalf {
						continue // transparent outside seal
					}
					var c [4]float64
					if math.Abs(sd) <= borderHalf {
						c = inkRGBA
					} else {
						hit := false
						if vx >= 12.0 && vx <= 54.0 && vy >= 14.0 && vy <= 52.0 {
							for _, s := range segs {
								if distPointToSegmentSq(vx, vy, s.ax, s.ay, s.bx, s.by) <= strokeRSq {
									hit = true
									break
								}
							}
						}
						if hit {
							c = inkRGBA
						} else {
							c = bgRGBA
						}
					}
					rAcc += c[0]
					gAcc += c[1]
					bAcc += c[2]
					aAcc += c[3]
				}
			}

			if aAcc > 0.0 {
				invA := 255.0 / aAcc
				img.SetNRGBA(x, y, color.NRGBA{
					R: uint8(math.Round(rAcc * invA)),
					G: uint8(math.Round(gAcc * invA)),
					B: uint8(math.Round(bAcc * invA)),
					A: uint8(math.Round(aAcc * invSS2)),
				})
			}
		}
	}

	var buf bytes.Buffer
	enc := png.Encoder{CompressionLevel: png.BestCompression}
	if err := enc.Encode(&buf, img); err != nil {
		return nil, err
	}
	return buf.Bytes(), nil
}

func runIcon(args []string) error {
	fs := flag.NewFlagSet("icon", flag.ExitOnError)
	outFlag := fs.String("out", "", "Output path for hirari.ico (default: apps/windows/assets/hirari.ico)")
	if err := fs.Parse(args); err != nil {
		return err
	}

	outPath := *outFlag
	if outPath == "" {
		root, err := repoRoot()
		if err != nil {
			return err
		}
		outPath = filepath.Join(root, "apps", "windows", "assets", "hirari.ico")
	}

	sizes := []int{16, 32, 48, 256}
	polyline := sampleBeziers(48)

	type iconFrame struct {
		size int
		data []byte
	}
	frames := make([]iconFrame, 0, len(sizes))
	for _, sz := range sizes {
		pngBytes, err := renderIconPNG(sz, polyline)
		if err != nil {
			return err
		}
		frames = append(frames, iconFrame{size: sz, data: pngBytes})
	}

	var out bytes.Buffer
	// ICO header: reserved=0, type=1 (icon), count=len(frames)
	_ = binary.Write(&out, binary.LittleEndian, [3]uint16{0, 1, uint16(len(frames))})

	offset := uint32(6 + 16*len(frames))
	for _, f := range frames {
		dim := uint8(f.size)
		if f.size == 256 {
			dim = 0
		}
		entry := struct {
			Width      uint8
			Height     uint8
			ColorCount uint8
			Reserved   uint8
			Planes     uint16
			BitCount   uint16
			BytesInRes uint32
			ImageOff   uint32
		}{
			Width:      dim,
			Height:     dim,
			ColorCount: 0,
			Reserved:   0,
			Planes:     1,
			BitCount:   32,
			BytesInRes: uint32(len(f.data)),
			ImageOff:   offset,
		}
		_ = binary.Write(&out, binary.LittleEndian, entry)
		offset += uint32(len(f.data))
	}
	for _, f := range frames {
		out.Write(f.data)
	}

	if err := os.MkdirAll(filepath.Dir(outPath), 0o755); err != nil {
		return err
	}
	if err := os.WriteFile(outPath, out.Bytes(), 0o644); err != nil {
		return err
	}
	fmt.Printf("Generated %s (%d bytes, sizes=%v)\n", outPath, out.Len(), sizes)
	return nil
}
