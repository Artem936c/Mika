package mika.editor

import com.intellij.openapi.project.Project
import com.intellij.openapi.vfs.VirtualFile
import com.intellij.xdebugger.XDebuggerManager

internal class DebugTools : ProductModule {
    override val id = "debugger"
    override fun pausedLine(project: Project, file: VirtualFile): Int? {
        val current = XDebuggerManager.getInstance(project).currentSession ?: return null
        val position = current.currentPosition ?: return null
        return (position.line + 1).takeIf { current.isSuspended && position.file == file && it > 0 }
    }
}
