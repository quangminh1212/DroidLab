package dev.droidlab.agent

import android.app.Application
import dev.droidlab.agent.report.Reporter

/** Installs the crash recorder as early as possible and sends any report left from last time. */
class DroidLabApp : Application() {
    override fun onCreate() {
        super.onCreate()
        val reporter = Reporter(this)
        val previous = Thread.getDefaultUncaughtExceptionHandler()
        Thread.setDefaultUncaughtExceptionHandler { thread, error ->
            reporter.saveCrash(error)
            previous?.uncaughtException(thread, error)
        }
        Thread { reporter.flushQueue() }.apply { isDaemon = true }.start()
    }
}
