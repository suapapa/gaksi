package ravartar

import (
	"context"
	"os"
	"testing"
	"time"

	ravartarv1 "github.com/suapapa/ravartar/packages/go/ravartarv1"
)

func TestLiveGRPCServer(t *testing.T) {
	addr := os.Getenv("RAVARTAR_GRPC_ADDR")
	if addr == "" {
		t.Skip("RAVARTAR_GRPC_ADDR is not set")
	}
	ctx, cancel := context.WithTimeout(context.Background(), 8*time.Second)
	defer cancel()

	client, err := Dial(ctx, addr)
	if err != nil {
		t.Fatalf("dial: %v", err)
	}
	defer client.Close()

	health, err := client.Health(ctx)
	if err != nil {
		t.Fatalf("health: %v", err)
	}
	if health.Status != "ok" || health.Character == "" {
		t.Fatalf("health = %+v", health)
	}

	expr, err := client.SetExpression(ctx, "smile", nil)
	if err != nil {
		t.Fatalf("expression: %v", err)
	}
	if expr.Expr != "smile" {
		t.Fatalf("expr = %s", expr.Expr)
	}

	if _, err := client.PlayMotion(ctx, "nod"); err != nil {
		t.Fatalf("motion: %v", err)
	}

	talk, err := client.Talk(ctx, &ravartarv1.TalkRequest{
		Open:  Float64(0.75),
		Form:  Float64(0.2),
		TtlMs: Uint64(180),
	})
	if err != nil {
		t.Fatalf("talk: %v", err)
	}
	if talk.LiveTalkOpen < 0.74 || talk.LiveTalkOpen > 0.76 {
		t.Fatalf("live talk open = %v", talk.LiveTalkOpen)
	}

	state, err := client.State(ctx)
	if err != nil {
		t.Fatalf("state: %v", err)
	}
	if state.Expr != "smile" {
		t.Fatalf("state expr = %s", state.Expr)
	}

	stream, err := client.WatchState(ctx, 20)
	if err != nil {
		t.Fatalf("watch: %v", err)
	}
	watched, err := stream.Recv()
	if err != nil {
		t.Fatalf("watch recv: %v", err)
	}
	if watched.Character != health.Character {
		t.Fatalf("watched character = %s", watched.Character)
	}

	if _, err := client.Reset(ctx, Bool(true), Bool(true)); err != nil {
		t.Fatalf("reset: %v", err)
	}
}
