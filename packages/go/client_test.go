package ravartar

import (
	"context"
	"testing"
)

func TestDialUsesDefaultAddress(t *testing.T) {
	client, err := Dial(context.Background(), "", WithToken("secret"))
	if err != nil {
		t.Fatalf("dial: %v", err)
	}
	defer client.Close()
	if client.token != "secret" {
		t.Fatalf("token = %q", client.token)
	}
	if client.RPC() == nil {
		t.Fatal("generated client is nil")
	}
}

func TestOptionalHelpers(t *testing.T) {
	if *Float64(0.4) != 0.4 || !*Bool(true) || *Uint64(180) != 180 || *String("manual") != "manual" {
		t.Fatal("optional helpers returned unexpected values")
	}
	if *Uint32(520) != 520 || *Int32(12) != 12 {
		t.Fatal("integer helpers returned unexpected values")
	}
}
