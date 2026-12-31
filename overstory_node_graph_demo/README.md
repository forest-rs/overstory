# overstory_node_graph_demo

`overstory_node_graph_demo` is a focused native showcase for an element-based
node graph built with Overstory, `understory_node_graph`, and
`understory_view2d`.

Run the demo and its headless interaction tests with

```sh
cargo run -p overstory_node_graph_demo
cargo test -p overstory_node_graph_demo
```

Drag nodes to move them, drag the background to pan, and scroll to zoom
around the pointer. Drag an output to an input to connect them. Select a
wire and click **Disconnect** to remove it.

One `Ui::action_handler` owns the document, session, projection and retained
view. The viewport sends actions with local coordinates. Understory picks
nodes, ports and wires against the same geometry used to draw them. Selecting
a wire creates a button whose callback sends its edge ID back to the handler.

The grid uses two paths and each wire uses one. Moving a node updates its
placement, its ports and the paths of its incident wires. A connection
preview has a dedicated path. The tests check that moving the preview
updates a single surface without layout. Pan and zoom visit the whole
mounted graph in this six-node example.

## License

Licensed under either Apache-2.0 or MIT, at your option. See the repository root
for license details.
