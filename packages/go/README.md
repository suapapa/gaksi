# Ravatar Go client

Go package for the local Ravatar gRPC API. The server listens on `127.0.0.1:7781` by default and exposes the same controls as the REST API.

```go
package main

import (
	"context"
	"fmt"
	"log"

	ravatar "github.com/suapapa/ravatar/packages/go"
	ravatarv1 "github.com/suapapa/ravatar/packages/go/ravatarv1"
)

func main() {
	ctx := context.Background()
	client, err := ravatar.Dial(ctx, ravatar.DefaultAddr)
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
	if _, err := client.Talk(ctx, &ravatarv1.TalkRequest{
		Open:  ravatar.Float64(0.75),
		Form:  ravatar.Float64(0.2),
		TtlMs: ravatar.Uint64(180),
	}); err != nil {
		log.Fatal(err)
	}
}
```

When `RAVATAR_API_TOKEN` is set, pass the same token with `ravatar.WithToken(token)`. `Health` stays callable without it.

Generated stubs live in `ravatarv1` and come from `proto/ravatar/v1/ravatar.proto`. Regenerate them with:

```sh
PATH="$(go env GOPATH)/bin:$PATH" protoc \
  --proto_path=../../proto \
  --go_out=. --go_opt=module=github.com/suapapa/ravatar/packages/go \
  --go-grpc_out=. --go-grpc_opt=module=github.com/suapapa/ravatar/packages/go \
  ravatar/v1/ravatar.proto
```
