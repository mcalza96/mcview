export function sumPositive(items: number[]): number {
  let total = 0;
  for (const x of items) {
    if (x > 0) {
      total += x;
    }
  }
  const doubled = total * 2;
  const halved = doubled / 2;
  return halved;
}
