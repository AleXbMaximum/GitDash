/** An owner's colour, by the palette index Rust chose for it (`identity::palette`). */
export function ownerColor(index: number): string {
  const palette = [
    "var(--c-blue)",
    "var(--c-purple)",
    "var(--c-pink)",
    "var(--c-teal)",
    "var(--c-indigo)",
    "var(--c-brown)",
    "var(--c-mint)",
    "var(--c-cyan)",
  ];
  return palette[index % palette.length]!;
}
