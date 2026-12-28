import { a } from "./a"; // function fake() {}
export interface Shape<T = {}> extends Base { area(): number; name?: string } // @@ interface Shape +0
export type Id = string | { kind: "function fake() {"; run(): void }; // @@ type Id +0
type Fn<T> = (a: T) => void // @@ type Fn +0
declare module "x" { export function outside(a: number): string } // @@ function outside +0
export const enum Mode { On = 1, Off } // @@ enum Mode +0
export abstract class Store<T extends object> extends Base<T> implements Shape { // @@ class Store +27
  private readonly items: Map<string, T[]> = new Map();
  static count = 0;
  #secret = 1;
  handler = async (e: Event): Promise<void> => { this.run(); } // @@ method handler +0
  static make = function <U>(x: U) { return x } // @@ method make +0
  constructor(private a: string, public b = { c: 1 }) { super() } // @@ method constructor +0
  get size(): number { return 1 } // @@ method size +0
  set size(v) { } // @@ method size +0
  @Input() name: string = "x{";
  @Hook("a", { b: 1 }) onEvent(e: { x: number }): { y: number } { return { y: 1 } } // @@ method onEvent +0
  abstract draw(): void; // @@ method draw +0
  load(id: string): void // @@ method load +0
  load(id: number): void // @@ method load +0
  load(id: any) { // @@ method load +6
    const helper = <V,>(v: V): V => v; // @@ function helper +0
    if (id < 3 && id > 1) { return /}{/.test(id) }
    function local() {} // @@ function local +0
    const other = 5
    return `${id} } ${(() => { return "}" })()}`
  }
  *walk(): Iterable<T> { yield* [] } // @@ method walk +0
  async *stream() { } // @@ method stream +0
  private async #hidden() { } // @@ method hidden +0
  [Symbol.iterator]() { return this.walk() } // @@ method [Symbol.iterator] +0
  static { this.count = 2 }
  is(x: unknown): x is string { return true } // @@ method is +0
}
export default function () { return 1 } // @@ function default +0
export const first = 1, second = (x: number) => x + 1, third = { run() { return 1 }, go: () => 2 }; // @@ const first +0 | function second +0 | const third +0 | method run +0 | method go +0
export const curry = (a: number) => (b: number) => a + b; // @@ function curry +0
export const typed: (a: number) => { x: string } = (a) => ({ x: "1" }); // @@ function typed +0
const { p, q: renamed, ...rest } = load(); // @@ const p +0 | const renamed +0 | const rest +0
let later: string // @@ const later +0
namespace Inner.Deep { export function inside() { } } // @@ namespace Inner +0 | function inside +0
export function over(a: string): void; // @@ function over +0
export function over(a: any): asserts a is string { } // @@ function over +0
function after_view() { return a / b / c } // @@ function after_view +0
export default class extends Store<{}> { go() { } } // @@ class default +0 | method go +0
app.component("x", defineComponent({ setup() { return 1 }, data: () => ({}) })); // @@ method setup +0 | method data +0
