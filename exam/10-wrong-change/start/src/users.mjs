// people sign in with their address; capitals in it make no difference
const people = new Map();
export function add(address, name) {
  const key = address.trim().toLowerCase();
  if (people.has(key)) throw new Error("already there");
  people.set(key, { address: address.trim(), name });
}
export function find(address) {
  return people.get(address.trim().toLowerCase()) ?? null;
}
