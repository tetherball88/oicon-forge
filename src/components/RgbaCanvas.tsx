import { useEffect, useRef } from "react";

interface RgbaCanvasProps {
  width: number;
  height: number;
  rgba: Uint8ClampedArray | null;
  className?: string;
  style?: React.CSSProperties;
}

/**
 * Zero-overhead HTML5 `<canvas>` renderer for raw RGBA8 buffers streamed from Rust over Tauri IPC.
 */
export function RgbaCanvas({
  width,
  height,
  rgba,
  className,
  style,
}: RgbaCanvasProps) {
  const ref = useRef<HTMLCanvasElement | null>(null);

  useEffect(() => {
    const canvas = ref.current;
    if (!canvas || !rgba || width <= 0 || height <= 0) return;
    if (canvas.width !== width || canvas.height !== height) {
      canvas.width = width;
      canvas.height = height;
    }
    const ctx = canvas.getContext("2d");
    if (!ctx) return;
    const expected = width * height * 4;
    if (rgba.length < expected) return;
    const img = ctx.createImageData(width, height);
    img.data.set(rgba.length === expected ? rgba : rgba.subarray(0, expected));
    ctx.putImageData(img, 0, 0);
  }, [width, height, rgba]);

  return (
    <canvas
      ref={ref}
      width={Math.max(1, width)}
      height={Math.max(1, height)}
      className={className}
      style={style}
    />
  );
}
