import React from "react";
const view = <div className="x">it's {items.map((i) => <b key={i}>don't</b>)} function nope() </div>; // @@ const view +0
export function Page({ a }: Props): JSX.Element { // @@ function Page +13
  const [n, setN] = useState<number>(0);
  const onClick = () => setN(n + 1); // @@ function onClick +0
  if (n < 3 && a > 2) return <></>;
  return (
    <Layout.Main title="it's { not code" onClose={() => { function inside() {} }} {...a}> {/* @@ function inside +0 */}
      {/* function commented() {} */}
      {n > 1 ? <br /> : <Foo<T> x='"' />}
      Don't call function fake() {"{"} here /* or here
      <style>{`a { b: ${n} }`}</style>
      <p>a &lt; b // no comment</p>
    </Layout.Main>
  );
}
const generic = <T,>(x: T): T => x; // @@ function generic +0
const other = <T extends object>(x: T) => { return x }; // @@ function other +0
function last() { return a < b || c > d } // @@ function last +0
