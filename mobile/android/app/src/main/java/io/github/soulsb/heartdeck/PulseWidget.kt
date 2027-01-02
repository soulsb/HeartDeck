package io.github.soulsb.heartdeck

import android.app.PendingIntent
import android.appwidget.AppWidgetManager
import android.appwidget.AppWidgetProvider
import android.content.ComponentName
import android.content.Context
import android.content.Intent
import android.widget.RemoteViews

/** The heart rate on the home screen. */
class PulseWidget : AppWidgetProvider() {
    override fun onUpdate(context: Context, manager: AppWidgetManager, ids: IntArray) {
        manager.updateAppWidget(ids, views(context, Now.state))
    }

    companion object {
        fun show(context: Context, state: State) {
            val manager = AppWidgetManager.getInstance(context) ?: return
            val widget = ComponentName(context, PulseWidget::class.java)
            if (manager.getAppWidgetIds(widget).isNotEmpty()) manager.updateAppWidget(widget, views(context, state))
        }

        private fun views(context: Context, state: State): RemoteViews {
            val open = PendingIntent.getActivity(context, 1, Intent(context, MainActivity::class.java), PendingIntent.FLAG_IMMUTABLE)
            val note = if (state.bpm != null) R.string.bpm else if (state.running) words(state.sensor) else R.string.widget_off
            return RemoteViews(context.packageName, R.layout.widget).apply {
                setTextViewText(R.id.widget_bpm, state.bpm?.toString() ?: context.getString(R.string.no_bpm))
                setTextViewText(R.id.widget_note, context.getString(note))
                setOnClickPendingIntent(R.id.widget, open)
            }
        }
    }
}
