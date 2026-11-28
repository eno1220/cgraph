import { helper } from "./helper.js";

export interface Renderer {
  render(): string;
}

export type Label = string;

export class View implements Renderer {
  render(): Label {
    return helper();
  }
}

export const runTs = () => <span>{helper()}</span>;
