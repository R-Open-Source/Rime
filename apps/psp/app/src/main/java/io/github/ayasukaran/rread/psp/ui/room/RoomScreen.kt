package io.github.ayasukaran.rread.psp.ui.room

import androidx.compose.runtime.*
import androidx.lifecycle.Lifecycle
import androidx.lifecycle.LifecycleEventObserver
import androidx.lifecycle.compose.LocalLifecycleOwner
import androidx.lifecycle.compose.collectAsStateWithLifecycle
import androidx.lifecycle.viewmodel.compose.viewModel
import com.pico.spatial.ui.platform.containers.LocalSpatialNavigator
import io.github.ayasukaran.rread.shared.ui.reader.Command
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.launch

@Composable
internal fun RoomScreen(attached: Boolean) {
    val model = viewModel<RoomViewModel>()
    val state by model.state.collectAsStateWithLifecycle()
    val navigator = LocalSpatialNavigator.current
    val owner = LocalLifecycleOwner.current
    val scope = rememberCoroutineScope()
    LaunchedEffect(attached) { model.lifecycle(attached) }
    DisposableEffect(owner, navigator) {
        val observer = LifecycleEventObserver { _, event ->
            if (event == Lifecycle.Event.ON_DESTROY && model.state.value.active) {
                scope.launch(Dispatchers.Main.immediate) { navigator.closeStage() }
            }
        }
        owner.lifecycle.addObserver(observer)
        onDispose { owner.lifecycle.removeObserver(observer) }
    }
    Command(state.label, selected = state.active, enabled = state.enabled) { model.toggle(navigator) }
}
