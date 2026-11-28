package client
import support.helper

interface Renderer {
    fun render(): Int
}

class View : Renderer {
    override fun render(): Int = helper()

    fun refresh(): Int {
        return this.render()
    }
}

fun runKotlin(view: View): Int = view.refresh()
