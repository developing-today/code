# WireGuard Peer & AllowedIPs Planner

Plan a small WireGuard tunnel before you write any config. Set the tunnel
subnet, add peers, give each one its AllowedIPs, and the planner shows which
networks overlap and which peer WireGuard will send that traffic to.

```text
subnet 10.6.0.0/24
peer laptop 10.6.0.2
allow laptop 10.6.0.0/24
peer phone
allow phone 10.6.0.0/25
```

This interface takes the subnet's first address. A peer added without an
address gets the next free one. Each peer starts with its own address as a
`/32`.

| Command                          | What it does                                     |
| -------------------------------- | ------------------------------------------------ |
| `subnet <cidr>`                  | Sets the tunnel network, from `/8` to `/30`.     |
| `peer <name> [address]`          | Adds a peer at that address or the next free one |
| `allow <name> <cidr,cidr…>`      | Replaces the peer's AllowedIPs.                  |
| `endpoint <name> <host:port>`    | Sets where the peer is reached, or `none`.       |
| `keepalive <name> <secs \| off>` | Sets PersistentKeepalive.                        |
| `remove <name>`                  | Removes a peer.                                  |
| `listen <port>`                  | Sets this interface's UDP ListenPort.            |
| `config` / `summary`             | Switches between the config and the plan.        |

## Overlaps

WireGuard routes by the longest matching prefix, and an exact prefix belongs
to one peer only. So when one peer's AllowedIPs sit inside another's, the
planner names the peer that wins; when two peers list the same network, it
says the later peer keeps it. It also flags a peer whose AllowedIPs leave out
its own tunnel address.

## Keys

The planner never makes or stores keys. The config shows `<…>` placeholders;
make each key on its own device with `wg genkey` and `wg pubkey`. IPv4 only.
