// one page of a list; page 1 is the first
export function page(list, n, size = 20) {
  const pages = Math.max(1, Math.ceil(list.length / size));
  const at = Math.min(Math.max(1, n), pages);
  return { rows: list.slice((at - 1) * size, at * size), at, pages };
}
