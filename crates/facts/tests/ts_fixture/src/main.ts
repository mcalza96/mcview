import { Greeter, helper } from "./util";

export function run(seed: number): number {
  const greeter = new Greeter();
  const label = greeter.greet("hola");
  return helper(seed + label.text.length);
}

export const doubled = (value: number): number => helper(value) * 2;
