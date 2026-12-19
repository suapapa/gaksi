# Gaksi Go client

Go package for the local Gaksi gRPC API. The server listens on `127.0.0.1:7781` by default and exposes the same controls as the REST API.

```go
package main

import (
	"context"
	"fmt"
	"log"

	gaksi "github.com/suapapa/gaksi/packages/go"
	gaksiv1 "github.com/suapapa/gaksi/packages/go/gaksiv1"
)

func main() {
	ctx := context.Background()
	client, err := gaksi.Dial(ctx, gaksi.DefaultAddr)
	if err != nil {
		log.Fatal(err)
	}
	defer client.Close()

	health, err := client.Health(ctx)
	if err != nil {
		log.Fatal(err)
	}
	fmt.Println(health.Status, health.Character)

	if _, err := client.SetExpression(ctx, "smile", nil); err != nil {
		log.Fatal(err)
	}
	if _, err := client.PlayMotion(ctx, "nod"); err != nil {
		log.Fatal(err)
	}
	if _, err := client.Talk(ctx, &gaksiv1.TalkRequest{
		Open:  gaksi.Float64(0.75),
		Form:  gaksi.Float64(0.2),
		TtlMs: gaksi.Uint64(180),
	}); err != nil {
		log.Fatal(err)
	}
}
```

When `GAKSI_API_TOKEN` is set, pass the same token with `gaksi.WithToken(token)`. `Health` stays callable without it.

Generated stubs live in `gaksiv1` and come from `proto/gaksi/v1/gaksi.proto`. Regenerate them with:

```sh
PATH="$(go env GOPATH)/bin:$PATH" protoc \
  --proto_path=../../proto \
  --go_out=. --go_opt=module=github.com/suapapa/gaksi/packages/go \
  --go-grpc_out=. --go-grpc_opt=module=github.com/suapapa/gaksi/packages/go \
  gaksi/v1/gaksi.proto
```
