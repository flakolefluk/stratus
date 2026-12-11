package main

import (
	"context"
	"flag"
	"log"

	"github.com/hashicorp/terraform-plugin-framework/providerserver"

	"github.com/flakolefluk/stratus/packages/terraform-provider/internal/provider"
)

// version is set at build time with -ldflags "-X main.version=...".
var version = "0.1.0"

func main() {
	var debug bool
	flag.BoolVar(&debug, "debug", false, "run the provider with debugger support")
	flag.Parse()

	err := providerserver.Serve(context.Background(), provider.New(version), providerserver.ServeOpts{
		Address: "registry.terraform.io/flakolefluk/stratus",
		Debug:   debug,
	})
	if err != nil {
		log.Fatal(err)
	}
}
