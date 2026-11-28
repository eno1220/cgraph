import { helper } from "./helper.mjs";

export class Base {
  getValue() {
    return helper();
  }
}

export class View extends Base {
  render() {
    return <span>{this.getValue()}</span>;
  }

  refresh = () => this.render();
}
export const runJs = () => helper();
