from .helper import helper

class Base:
    def run(self) -> int:
        return helper()

class View(Base):
    async def render(self) -> int:
        return self.run()

    # Called by the CLI.
    @staticmethod
    def refresh() -> int:
        return helper()

def run_py(view: View) -> int:
    return view.refresh()
