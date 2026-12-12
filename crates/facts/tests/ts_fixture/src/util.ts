export interface Label {
  text: string;
}

export function helper(value: number): number {
  return value + 1;
}

export class Greeter {
  greet(name: string): Label {
    return { text: name };
  }
}
