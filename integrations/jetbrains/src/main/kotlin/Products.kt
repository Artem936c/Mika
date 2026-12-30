package mika.editor

import com.intellij.openapi.extensions.ExtensionPointName
import com.intellij.openapi.project.Project
import com.intellij.openapi.vfs.VirtualFile

// Registered only from the corresponding optional plugin descriptor. The
// common editor never links a Rider backend, a data source or a debugger class.
internal interface ProductModule {
    val id: String
    fun pausedLine(project: Project, file: VirtualFile): Int? = null

    companion object {
        private val point = ExtensionPointName.create<ProductModule>("mika.editor.local.module")
        fun available() = point.extensionList
    }
}

internal open class Language(final override val id: String) : ProductModule
internal class JavaTools : Language("java")
internal class KotlinTools : Language("kotlin")
internal class PythonTools : Language("python")
internal class JavascriptTools : Language("javascript")
internal class RiderTools : Language("rider")
internal class CppTools : Language("cpp")
internal class GoTools : Language("go")
internal class PhpTools : Language("php")
internal class RustTools : Language("rust")
internal class DatabaseTools : Language("database")
