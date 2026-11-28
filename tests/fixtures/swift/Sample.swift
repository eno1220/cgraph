import Foundation

protocol Renderer {
    func render() -> Int
}

struct View: Renderer {
    func render() -> Int {
        return helper()
    }
}

extension View {
    func refresh() -> Int {
        return self.render()
    }
}

func helper() -> Int { 42 }
func runSwift(view: View) -> Int { view.refresh() }
