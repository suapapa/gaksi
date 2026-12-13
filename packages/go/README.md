# Ravatar Go client

Go package for the local Ravatar gRPC API. The server listens on `127.0.0.1:7781` by default and exposes the same controls as the REST API.

```go
package main

import (
	"context"
	"fmt"
	"log"

	ravartar "github.com/suapapa/ravartar/packages/go"
	ravartarv1 "github.com/suapapa/ravartar/packages/go/ravartarv1"
)

func main() {
	ctx := context.Background()
	client, err := ravartar.Dial(ctx, ravartar.DefaultAddr)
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
	if _, err := client.Talk(ctx, &ravartarv1.TalkRequest{
		Open:  ravartar.Float64(0.75),
		Form:  ravartar.Float64(0.2),
		TtlMs: ravartar.Uint64(180),
	}); err != nil {
		log.Fatal(err)
	}
}
```

When `RAVARTAR_API_TOKEN` is set, pass the same token with `ravartar.WithToken(token)`. `Health` stays callable without it.

Generated stubs live in `ravartarv1` and come from `proto/ravartar/v1/ravartar.proto`. Regenerate them with:

```sh
PATH="$(go env GOPATH)/bin:$PATH" protoc \
  --proto_path=../../proto \
  --go_out=. --go_opt=module=github.com/suapapa/ravartar/packages/go \
  --go-grpc_out=. --go-grpc_opt=module=github.com/suapapa/ravartar/packages/go \
  ravartar/v1/ravartar.proto
```
